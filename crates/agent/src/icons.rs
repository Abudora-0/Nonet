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
        _ => FILE,
    }
}
