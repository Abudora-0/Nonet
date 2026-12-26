//! Line icons on a 24 unit grid (the same set the approved design uses). Stroked, round caps.

pub const SEARCH: &[&str] = &["M4 11a7 7 0 1 0 14 0a7 7 0 1 0-14 0Z", "M20 20l-4-4"];
pub const SWITCH: &[&str] = &["M5 7h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V9a2 2 0 0 1 2-2Z", "M8 7V5h13v11h-5"];
pub const CLIPBOARD: &[&str] = &["M7 5h10a2 2 0 0 1 2 2v12a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V7a2 2 0 0 1 2-2Z", "M9 3h6v4H9z", "M9 12h6M9 16h4"];
pub const SCREENSHOT: &[&str] = &["M4 9V4h5M15 4h5v5M20 15v5h-5M9 20H4v-5", "M9 12a3 3 0 1 0 6 0a3 3 0 1 0-6 0Z"];
pub const APPS: &[&str] = &[
    "M5 4h4a1 1 0 0 1 1 1v4a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1V5a1 1 0 0 1 1-1Z",
    "M15 4h4a1 1 0 0 1 1 1v4a1 1 0 0 1-1 1h-4a1 1 0 0 1-1-1V5a1 1 0 0 1 1-1Z",
    "M5 14h4a1 1 0 0 1 1 1v4a1 1 0 0 1-1 1H5a1 1 0 0 1-1-1v-4a1 1 0 0 1 1-1Z",
    "M15 14h4a1 1 0 0 1 1 1v4a1 1 0 0 1-1 1h-4a1 1 0 0 1-1-1v-4a1 1 0 0 1 1-1Z",
];
pub const MEDIA: &[&str] = &["M7 5l12 7-12 7z"];
pub const SHELF: &[&str] = &["M4 13l3-8h10l3 8v6H4z", "M4 13h5l1 3h4l1-3h5"];
pub const DOWNLOADS: &[&str] = &["M12 4v10", "M8 10.5l4 4 4-4", "M5 19h14"];
pub const FOLDERS: &[&str] = &["M3 7h7l2 2h9v10H3z", "M3 11h18"];
pub const NOTE: &[&str] = &["M5 19l1-4L16 5l3 3L9 18z", "M14 7l3 3"];

pub const FILE: &[&str] = &["M6 3h8l4 4v14H6z", "M14 3v4h4"];
pub const FOLDER: &[&str] = &["M3 7h7l2 2h9v10H3z"];
pub const TEXT: &[&str] = &["M5 6h14M5 12h14M5 18h9"];
pub const IMAGE: &[&str] = &[
    "M6 5h12a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V7a2 2 0 0 1 2-2Z",
    "M8 9.5a1.5 1.5 0 1 0 3 0a1.5 1.5 0 1 0-3 0Z",
    "M4 17l5-4 4 3 3-2 4 3",
];
pub const CLOSE: &[&str] = &["M6 6l12 12M18 6L6 18"];

pub const PLAY_PAUSE: &[&str] = &["M5 5l8 7-8 7z", "M16 5v14M20 5v14"];
pub const NEXT: &[&str] = &["M6 5l9 7-9 7z", "M18 5v14"];
pub const PREV: &[&str] = &["M18 5l-9 7 9 7z", "M6 5v14"];
pub const VOL_DOWN: &[&str] = &["M4 9v6h4l5 4V5L8 9z", "M16.5 9.5a3.5 3.5 0 0 1 0 5"];
pub const VOL_UP: &[&str] = &["M4 9v6h4l5 4V5L8 9z", "M16.5 9.5a3.5 3.5 0 0 1 0 5", "M19 7a7 7 0 0 1 0 10"];
pub const VOL_MUTE: &[&str] = &["M4 9v6h4l5 4V5L8 9z", "M16 9l5 6M21 9l-5 6"];
pub const MIC: &[&str] = &["M9 6a3 3 0 0 1 6 0v6a3 3 0 0 1-6 0z", "M6 11a6 6 0 0 0 12 0", "M12 17v4"];
pub const STOP: &[&str] = &["M7 7h10v10H7z"];
pub const CREATE: &[&str] = &["M12 5v14M5 12h14"];
pub const MIC_OFF: &[&str] = &["M9 6a3 3 0 0 1 6 0v6a3 3 0 0 1-6 0z", "M6 11a6 6 0 0 0 12 0", "M12 17v4", "M4 4l16 16"];
pub const MORE: &[&str] = &["M7 10l5 5 5-5"];
pub const PLAY: &[&str] = &["M8 5l11 7-11 7z"];
pub const PAUSE: &[&str] = &["M8 5v14M16 5v14"];
pub const TRASH: &[&str] = &["M5 7h14", "M9 7V4h6v3", "M7 7l1 13h8l1-13"];
pub const CHECK: &[&str] = &["M6 12.5l4 4 8-9"];
pub const UNDO: &[&str] = &["M9 7L4 12l5 5", "M4 12h10a5 5 0 0 1 5 5v2"];
pub const KEY: &[&str] = &["M4 15a4 4 0 1 0 8 0a4 4 0 1 0-8 0Z", "M11 12l9-9M16 7l3 3"];
pub const PAINT: &[&str] = &["M4 5h13v5H4z", "M17 7h3v6h-8v3", "M10 16h4v5h-4z"];
pub const GAUGE: &[&str] = &["M4 17a8.5 8.5 0 1 1 16 0", "M12 15l4-5"];
pub const CHART: &[&str] = &["M4 20h16", "M7 16v-5M12 16V6M17 16v-8"];
pub const CPU: &[&str] = &["M7 7h10v10H7z", "M10 7V4M14 7V4M10 20v-3M14 20v-3M7 10H4M7 14H4M20 10h-3M20 14h-3"];
pub const MEMORY: &[&str] = &["M3 8h18v8H3z", "M7 11v2M11 11v2M15 11v2", "M6 16v3M12 16v3M18 16v3"];
pub const DISK: &[&str] = &["M4 6h16v12H4z", "M4 14h16", "M16.5 16h.5"];
pub const CLOCK: &[&str] = &["M4 12a8 8 0 1 0 16 0a8 8 0 1 0-16 0Z", "M12 7v5l3 2"];
pub const WIFI: &[&str] = &["M4 10a12 12 0 0 1 16 0", "M7 13.5a7.5 7.5 0 0 1 10 0", "M10 17a3 3 0 0 1 4 0"];
pub const BATTERY: &[&str] = &["M4 8h14v8H4z", "M21 11v2", "M7 11v2M10 11v2"];
pub const POWER: &[&str] = &["M12 4v8", "M7.5 7a7 7 0 1 0 9 0"];

/// The colorful icon that stands in for a line icon on the older Windows looks.
pub fn art_name(paths: &[&str]) -> Option<&'static str> {
    const ART: [(&[&str], &str); 29] = [
        (SEARCH, "search"),
        (SWITCH, "switch"),
        (CLIPBOARD, "clipboard"),
        (SCREENSHOT, "screenshot"),
        (APPS, "apps"),
        (MEDIA, "media"),
        (SHELF, "shelf"),
        (NOTE, "note"),
        (DOWNLOADS, "downloads"),
        (FOLDERS, "folders"),
        (FOLDER, "folders"),
        (MIC, "voice"),
        (CREATE, "create"),
        (GAUGE, "usage"),
        (CHART, "stats"),
        (KEY, "passwords"),
        (PAINT, "customize"),
        (FILE, "file"),
        (TEXT, "text"),
        (IMAGE, "image"),
        (CLOCK, "clock"),
        (WIFI, "wifi"),
        (BATTERY, "battery"),
        (POWER, "power"),
        (DISK, "disk"),
        (CPU, "cpu"),
        (MEMORY, "memory"),
        (STOP, "stop"),
        (UNDO, "undo"),
    ];
    ART.iter().find(|(p, _)| *p == paths).map(|(_, name)| *name)
}

/// The wheel icon of a feature id.
pub fn for_feature(id: &str) -> &'static [&'static str] {
    match id {
        "search" => SEARCH,
        "switch" => SWITCH,
        "clipboard" => CLIPBOARD,
        "screenshot" => SCREENSHOT,
        "apps" => APPS,
        "media" => MEDIA,
        "shelf" => SHELF,
        "note" => NOTE,
        "downloads" => DOWNLOADS,
        "folders" => FOLDERS,
        "voice" => MIC,
        "create" => CREATE,
        "usage" => GAUGE,
        "stats" => CHART,
        "passwords" => KEY,
        "customize" => PAINT,
        _ => FILE,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_feature_has_colorful_art() {
        for f in nonet_core::theme::FEATURES {
            let name = art_name(for_feature(f.id)).unwrap_or_else(|| panic!("{}", f.id));
            assert!(nonet_core::art::names().any(|n| n == name), "{name}");
        }
    }
}
