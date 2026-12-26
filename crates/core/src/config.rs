use serde::{Deserialize, Serialize};
use std::fs;
use std::io;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    #[default]
    App,
    File,
    Folder,
    Url,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Kind::App => "App",
            Kind::File => "File",
            Kind::Folder => "Folder",
            Kind::Url => "Website",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Shortcut {
    pub code: String,
    pub name: String,
    #[serde(default)]
    pub kind: Kind,
    pub target: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub args: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pinned {
    pub name: String,
    pub target: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct General {
    pub start_with_windows: bool,
    pub disable_in_fullscreen: bool,
    pub first_run_done: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Numpad {
    pub enabled: bool,
    /// 0 released before this many ms counts as a tap.
    pub hold_ms: u32,
    /// "hold" (hold 0, type, release), "tap" (tap 0, then type), "direct" (no 0) or "either".
    pub mode: String,
    /// Pause after a tap or a digit before the code runs, in tap mode.
    pub wait_ms: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Wheel {
    pub middle_enabled: bool,
    pub middle_hold_ms: u32,
    /// Open at once on middle press instead of waiting for the hold time.
    pub middle_instant: bool,
    pub hotkey_enabled: bool,
    pub hotkey: String,
    /// Three-finger tap on a precision touchpad opens the wheel.
    pub touchpad_tap: bool,
    pub excluded_apps: Vec<String>,
    /// Feature ids on the wheel, clockwise from the top, eight to a page.
    pub slots: Vec<String>,
    /// Which set of features `slots` was written for. Missing in files from before the second page.
    #[serde(default)]
    pub version: u32,
    /// Opened by hold: releasing over a slice selects it.
    pub hold_release_selects: bool,
    /// Opened by hotkey: a click selects.
    pub hotkey_click_selects: bool,
    /// Codes typed with the wheel open run on "release" of the middle button, or only on "enter".
    pub codes_run_on: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Clipboard {
    pub enabled: bool,
    pub max_items: usize,
    pub max_image_mb: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Search {
    pub everything_path: String,
    pub recent_count: usize,
    /// Build a file index in the background when Search opens (used when Everything is not running).
    pub index: bool,
    /// Folders to search. Empty means every fixed drive.
    pub roots: Vec<String>,
    /// Extra folder names or paths to leave out of the index.
    pub skip: Vec<String>,
    /// Numpad / opens Search straight away.
    pub numpad_slash: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Shelf {
    pub keep_between_runs: bool,
}

/// Where Nonet keeps what it saves. An empty value means the default under %APPDATA%\Nonet.
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Storage {
    /// Folder that holds notes.txt.
    pub notes_dir: String,
    /// Folder that holds voice memos.
    pub memo_dir: String,
}

/// A file the Create feature can make, defined by the user.
#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct CreateItem {
    pub name: String,
    /// The default file name with its extension, such as "script.py".
    pub file: String,
    /// A file whose contents are copied into every new one. Empty for a blank file.
    pub template: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Appearance {
    /// One of the ids in `theme::THEMES`.
    pub theme: String,
    /// Frosted glass look for the wheel and pop-ups.
    pub glass: bool,
    /// One of the ids in `theme::STYLES`: which Windows Nonet looks like.
    pub style: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Config {
    pub general: General,
    pub numpad: Numpad,
    pub wheel: Wheel,
    pub clipboard: Clipboard,
    pub search: Search,
    pub shelf: Shelf,
    pub storage: Storage,
    pub appearance: Appearance,
    #[serde(rename = "pinned")]
    pub pinned: Vec<Pinned>,
    #[serde(rename = "folder", default = "default_folders")]
    pub folders: Vec<Pinned>,
    #[serde(rename = "shortcut")]
    pub shortcuts: Vec<Shortcut>,
    #[serde(rename = "create")]
    pub create_items: Vec<CreateItem>,
}

impl Default for General {
    fn default() -> Self {
        Self { start_with_windows: true, disable_in_fullscreen: true, first_run_done: false }
    }
}
impl Default for Numpad {
    fn default() -> Self {
        Self { enabled: true, hold_ms: 150, mode: "either".into(), wait_ms: 700 }
    }
}
pub fn default_folders() -> Vec<Pinned> {
    let f = |name: &str, target: &str| Pinned { name: name.into(), target: target.into() };
    vec![f("Desktop", "shell:Desktop"), f("Documents", "shell:Personal"), f("Downloads", "shell:Downloads"), f("Pictures", "shell:My Pictures")]
}

impl Default for Wheel {
    fn default() -> Self {
        Self {
            middle_enabled: true,
            middle_hold_ms: 200,
            middle_instant: false,
            hotkey_enabled: true,
            hotkey: "Alt+`".into(),
            touchpad_tap: true,
            excluded_apps: Vec::new(),
            slots: crate::theme::DEFAULT_SLOTS.iter().map(|s| s.to_string()).collect(),
            version: 2,
            hold_release_selects: true,
            hotkey_click_selects: true,
            codes_run_on: "release".into(),
        }
    }
}
impl Default for Clipboard {
    fn default() -> Self {
        Self { enabled: true, max_items: 25, max_image_mb: 8 }
    }
}
impl Default for Search {
    fn default() -> Self {
        Self { everything_path: String::new(), recent_count: 8, index: true, roots: Vec::new(), skip: Vec::new(), numpad_slash: true }
    }
}
impl Default for Shelf {
    fn default() -> Self {
        Self { keep_between_runs: false }
    }
}
impl Default for Appearance {
    fn default() -> Self {
        Self { theme: "system".into(), glass: false, style: "11".into() }
    }
}

impl Config {
    pub fn load_from(path: &Path) -> Config {
        match fs::read_to_string(path) {
            Ok(text) => {
                // Keep a file that cannot be read, or the next save would wipe it.
                if toml::from_str::<Config>(&text).is_err() {
                    let _ = fs::copy(path, path.with_extension("broken.toml"));
                }
                Self::parse(&text)
            }
            Err(_) => Config::default(),
        }
    }

    pub fn load() -> Config {
        Self::load_from(&crate::paths::config_file())
    }

    /// Bad input never takes the agent down: fall back to defaults.
    pub fn parse(text: &str) -> Config {
        let mut cfg: Config = toml::from_str(text).unwrap_or_default();
        cfg.shortcuts.retain(|s| crate::codes::is_valid(&s.code));
        cfg.numpad.hold_ms = cfg.numpad.hold_ms.clamp(50, 600);
        cfg.numpad.wait_ms = cfg.numpad.wait_ms.clamp(300, 2000);
        cfg.appearance.theme = crate::theme::normalize(&cfg.appearance.theme).into();
        cfg.appearance.style = crate::theme::STYLES[crate::theme::style_index(&cfg.appearance.style)].id.into();
        if cfg.wheel.version < 2 {
            if !cfg.wheel.slots.is_empty() {
                cfg.wheel.slots.extend(crate::theme::ADDED_IN_2.iter().map(|s| s.to_string()));
            }
            cfg.wheel.version = 2;
        }
        cfg.wheel.slots = crate::theme::normalize_slots(&cfg.wheel.slots);
        cfg.wheel.middle_hold_ms = cfg.wheel.middle_hold_ms.clamp(80, 1000);
        cfg.clipboard.max_items = cfg.clipboard.max_items.clamp(5, 100);
        cfg.create_items.retain(|i| !i.name.trim().is_empty() && crate::paths::valid_file_name(&i.file));
        cfg
    }

    pub fn style(&self) -> crate::theme::Style {
        crate::theme::style(&self.appearance.style)
    }

    /// XP and 95 had no see-through windows.
    pub fn glass(&self) -> bool {
        use crate::theme::Style;
        self.appearance.glass && !matches!(self.style(), Style::Xp | Style::Classic)
    }

    /// The file quick notes are appended to.
    pub fn notes_path(&self) -> std::path::PathBuf {
        let dir = self.storage.notes_dir.trim();
        if dir.is_empty() { crate::paths::notes_file() } else { Path::new(dir).join("notes.txt") }
    }

    /// The folder voice memos are written to.
    pub fn memo_folder(&self) -> std::path::PathBuf {
        let dir = self.storage.memo_dir.trim();
        if dir.is_empty() { crate::paths::data_dir().join("recordings") } else { std::path::PathBuf::from(dir) }
    }

    pub fn to_toml(&self) -> String {
        toml::to_string_pretty(self).unwrap_or_default()
    }

    pub fn save_to(&self, path: &Path) -> io::Result<()> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        // Write then rename so the agent never reads a half written file.
        let tmp = path.with_extension("toml.tmp");
        fs::write(&tmp, self.to_toml())?;
        fs::rename(&tmp, path)
    }

    pub fn save(&self) -> io::Result<()> {
        self.save_to(&crate::paths::config_file())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip() {
        let mut c = Config::default();
        c.shortcuts.push(Shortcut {
            code: "12".into(),
            name: "Gmail".into(),
            kind: Kind::Url,
            target: "https://mail.google.com".into(),
            args: String::new(),
        });
        let back = Config::parse(&c.to_toml());
        assert_eq!(back.shortcuts, c.shortcuts);
        assert_eq!(back.numpad.hold_ms, 150);
    }

    #[test]
    fn garbage_gives_defaults() {
        let c = Config::parse("this is = not [valid");
        assert!(c.shortcuts.is_empty());
        assert!(c.numpad.enabled);
    }

    #[test]
    fn older_wheels_get_the_new_features_once() {
        let c = Config::parse("[wheel]\nslots = ['apps', 'note']");
        assert_eq!(c.wheel.slots, ["apps", "note", "usage", "stats", "passwords", "customize"]);
        let mut c = c;
        c.wheel.slots.truncate(1);
        assert_eq!(Config::parse(&c.to_toml()).wheel.slots, ["apps"]);
    }

    #[test]
    fn invalid_codes_dropped() {
        let c = Config::parse("[[shortcut]]\ncode='0'\nname='x'\ntarget='y'\n[[shortcut]]\ncode='5'\nname='x'\ntarget='y'");
        assert_eq!(c.shortcuts.len(), 1);
    }
}
