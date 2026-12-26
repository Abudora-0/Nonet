//! Design tokens from the approved Nonet design. Colors are 0xRRGGBB with a separate alpha.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgba(pub u32, pub f32);

impl Rgba {
    pub const fn solid(rgb: u32) -> Self {
        Rgba(rgb, 1.0)
    }
    pub fn rgb(self) -> (f32, f32, f32) {
        let c = self.0;
        (((c >> 16) & 255) as f32 / 255.0, ((c >> 8) & 255) as f32 / 255.0, (c & 255) as f32 / 255.0)
    }
}

/// Which Windows the wheel, the pop-ups and the settings look like. Separate from the color theme.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Style {
    Eleven,
    Ten,
    Seven,
    Xp,
    Classic,
}

pub struct StyleInfo {
    pub style: Style,
    pub id: &'static str,
    pub name: &'static str,
}

pub const STYLES: [StyleInfo; 5] = [
    StyleInfo { style: Style::Eleven, id: "11", name: "Windows 11" },
    StyleInfo { style: Style::Ten, id: "10", name: "Windows 8 and 10" },
    StyleInfo { style: Style::Seven, id: "7", name: "Windows 7" },
    StyleInfo { style: Style::Xp, id: "xp", name: "Windows XP" },
    StyleInfo { style: Style::Classic, id: "95", name: "Windows 95" },
];

pub fn style_index(id: &str) -> usize {
    STYLES.iter().position(|s| s.id == id).unwrap_or(0)
}

/// Unknown ids mean the Windows 11 look.
pub fn style(id: &str) -> Style {
    STYLES[style_index(id)].style
}

impl Style {
    /// The older looks come with their own colors, so the color theme does not apply.
    pub fn own_colors(self) -> bool {
        matches!(self, Style::Seven | Style::Xp | Style::Classic)
    }

    pub fn font(self) -> &'static str {
        match self {
            Style::Eleven => "Segoe UI Variable Text",
            Style::Ten | Style::Seven => "Segoe UI",
            Style::Xp => "Tahoma",
            Style::Classic => "Microsoft Sans Serif",
        }
    }

    /// Height of the title bar on pop-ups. Only XP and 95 draw one.
    pub fn title_bar(self) -> f32 {
        match self {
            Style::Xp => 30.0,
            Style::Classic => 24.0,
            _ => 0.0,
        }
    }

    /// The corner radius this look uses where Windows 11 would use `r`.
    pub fn radius(self, r: f32) -> f32 {
        match self {
            Style::Eleven => r,
            Style::Ten | Style::Classic => 0.0,
            Style::Seven => r.min(6.0),
            Style::Xp => r.min(7.0),
        }
    }

    /// A chosen row or slice is filled with a strong color and its text turns white.
    pub fn solid_select(self) -> bool {
        matches!(self, Style::Xp | Style::Classic)
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub style: Style,
    pub dark: bool,
    /// Fill of a chosen row, and the text on it.
    pub select: Rgba,
    pub on_select: Rgba,
    /// The two ends of a title bar.
    pub title: Rgba,
    pub title_end: Rgba,
    pub surface: Rgba,
    pub solid: Rgba,
    pub border: Rgba,
    pub text: Rgba,
    pub secondary: Rgba,
    pub hover: Rgba,
    pub accent: Rgba,
    pub footer: Rgba,
    pub keycap_edge: Rgba,
    pub ok: Rgba,
    pub error: Rgba,
    pub folder: Rgba,
    // Settings window surfaces.
    pub bg: Rgba,
    pub card: Rgba,
    pub card_alt: Rgba,
    pub field: Rgba,
    pub on_accent: Rgba,
}

pub const LIGHT: Palette = Palette {
    style: Style::Eleven,
    dark: false,
    select: Rgba(0x000000, 0.055),
    on_select: Rgba::solid(0x1A1A1A),
    title: Rgba::solid(0x5B3FC4),
    title_end: Rgba::solid(0x5B3FC4),
    surface: Rgba(0xF9F9F9, 0.93),
    solid: Rgba::solid(0xFFFFFF),
    border: Rgba(0x000000, 0.10),
    text: Rgba::solid(0x1A1A1A),
    secondary: Rgba::solid(0x5F5F5F),
    hover: Rgba(0x000000, 0.055),
    accent: Rgba::solid(0x5B3FC4),
    footer: Rgba::solid(0xEFEFEF),
    keycap_edge: Rgba::solid(0x8A8A8A),
    ok: Rgba::solid(0x0F6B0F),
    error: Rgba::solid(0xB3261E),
    folder: Rgba::solid(0x9A6B00),
    bg: Rgba::solid(0xF3F3F3),
    card: Rgba::solid(0xFFFFFF),
    card_alt: Rgba::solid(0xFBFBFB),
    field: Rgba::solid(0xFFFFFF),
    on_accent: Rgba::solid(0xFFFFFF),
};

pub const DARK: Palette = Palette {
    style: Style::Eleven,
    dark: true,
    select: Rgba(0xFFFFFF, 0.075),
    on_select: Rgba::solid(0xFFFFFF),
    title: Rgba::solid(0xB9A6FF),
    title_end: Rgba::solid(0xB9A6FF),
    surface: Rgba(0x2C2C2C, 0.94),
    solid: Rgba::solid(0x323232),
    border: Rgba(0xFFFFFF, 0.10),
    text: Rgba::solid(0xFFFFFF),
    secondary: Rgba::solid(0xC5C5C5),
    hover: Rgba(0xFFFFFF, 0.075),
    accent: Rgba::solid(0xB9A6FF),
    footer: Rgba::solid(0x262626),
    keycap_edge: Rgba::solid(0x8A8A8A),
    ok: Rgba::solid(0x6CCB5F),
    error: Rgba::solid(0xFF99A4),
    folder: Rgba::solid(0xE0B04A),
    bg: Rgba::solid(0x202020),
    card: Rgba::solid(0x2B2B2B),
    card_alt: Rgba::solid(0x272727),
    field: Rgba(0xFFFFFF, 0.06),
    on_accent: Rgba::solid(0x1A1A1A),
};

/// Windows 7: white and pale blue with a steel frame.
const SEVEN: Palette = Palette {
    style: Style::Seven,
    surface: Rgba(0xF4F8FD, 0.96),
    border: Rgba(0x2B4A6F, 0.35),
    text: Rgba::solid(0x0C1C2E),
    secondary: Rgba::solid(0x4A5A6E),
    hover: Rgba(0x3399FF, 0.12),
    accent: Rgba::solid(0x1560B0),
    footer: Rgba::solid(0xDCE7F5),
    keycap_edge: Rgba::solid(0x707070),
    folder: Rgba::solid(0x9A6B00),
    bg: Rgba::solid(0xE3ECF7),
    card: Rgba::solid(0xFFFFFF),
    card_alt: Rgba::solid(0xF7FAFE),
    select: Rgba::solid(0xCBE3F9),
    on_select: Rgba::solid(0x0C1C2E),
    title: Rgba::solid(0xDDEBFA),
    title_end: Rgba::solid(0xB9D1EA),
    ..LIGHT
};

/// Windows XP, the Luna theme: beige windows with a blue frame.
const XP: Palette = Palette {
    style: Style::Xp,
    surface: Rgba(0xECE9D8, 1.0),
    border: Rgba::solid(0xACA899),
    text: Rgba::solid(0x000000),
    secondary: Rgba::solid(0x4A4A42),
    hover: Rgba(0x316AC5, 0.12),
    accent: Rgba::solid(0x0A50C8),
    footer: Rgba::solid(0xECE9D8),
    keycap_edge: Rgba::solid(0x003C74),
    folder: Rgba::solid(0x9A6B00),
    bg: Rgba::solid(0xECE9D8),
    card: Rgba::solid(0xFFFFFF),
    card_alt: Rgba::solid(0xF6F4EC),
    select: Rgba::solid(0x316AC5),
    on_select: Rgba::solid(0xFFFFFF),
    title: Rgba::solid(0x0058E6),
    title_end: Rgba::solid(0x2A86F8),
    ..LIGHT
};

/// Windows 95: the gray desktop, navy highlight and hard edges.
const CLASSIC: Palette = Palette {
    style: Style::Classic,
    surface: Rgba(0xC0C0C0, 1.0),
    border: Rgba::solid(0x808080),
    text: Rgba::solid(0x000000),
    secondary: Rgba::solid(0x262626),
    hover: Rgba(0x000000, 0.08),
    accent: Rgba::solid(0x000080),
    footer: Rgba::solid(0xC0C0C0),
    keycap_edge: Rgba::solid(0x000000),
    ok: Rgba::solid(0x005A00),
    error: Rgba::solid(0x8B0000),
    folder: Rgba::solid(0x6B4A00),
    bg: Rgba::solid(0xC0C0C0),
    card: Rgba::solid(0xC0C0C0),
    card_alt: Rgba::solid(0xC0C0C0),
    solid: Rgba::solid(0xFFFFFF),
    select: Rgba::solid(0x000080),
    on_select: Rgba::solid(0xFFFFFF),
    title: Rgba::solid(0x000080),
    title_end: Rgba::solid(0x000080),
    ..LIGHT
};

/// The colors for a Windows look with a color theme.
pub fn look(style: Style, theme: &str, system_dark: bool) -> Palette {
    match style {
        Style::Eleven => resolve(theme, system_dark),
        Style::Ten => {
            let p = resolve(theme, system_dark);
            Palette {
                style,
                surface: Rgba(p.surface.0, 0.98),
                select: Rgba(p.accent.0, if p.dark { 0.32 } else { 0.20 }),
                ..p
            }
        }
        Style::Seven => SEVEN,
        Style::Xp => XP,
        Style::Classic => CLASSIC,
    }
}

pub fn palette(dark: bool) -> Palette {
    if dark { DARK } else { LIGHT }
}

/// A theme as listed in the settings: its id, its name and the two swatch colors.
pub struct ThemeInfo {
    pub id: &'static str,
    pub name: &'static str,
    pub swatch: u32,
    pub accent: u32,
}

pub const THEMES: [ThemeInfo; 12] = [
    ThemeInfo { id: "system", name: "System", swatch: 0x808080, accent: 0x5B3FC4 },
    ThemeInfo { id: "light", name: "Light", swatch: 0xF3F3F3, accent: 0x5B3FC4 },
    ThemeInfo { id: "dark", name: "Dark", swatch: 0x202020, accent: 0xB9A6FF },
    ThemeInfo { id: "midnight", name: "Midnight", swatch: 0x101828, accent: 0x7AA2FF },
    ThemeInfo { id: "forest", name: "Forest", swatch: 0x14201A, accent: 0x6CCB8F },
    ThemeInfo { id: "ember", name: "Ember", swatch: 0x261B17, accent: 0xFF9F6B },
    ThemeInfo { id: "rose", name: "Rose", swatch: 0xFAF1F4, accent: 0xC2255C },
    ThemeInfo { id: "ocean", name: "Ocean", swatch: 0xEEF6FA, accent: 0x0B6FA4 },
    ThemeInfo { id: "dusk", name: "Dusk", swatch: 0x1A1426, accent: 0xC49BFF },
    ThemeInfo { id: "graphite", name: "Graphite", swatch: 0x17181A, accent: 0x4DD0C8 },
    ThemeInfo { id: "sand", name: "Sand", swatch: 0xF3EEE4, accent: 0x9A5B13 },
    ThemeInfo { id: "mint", name: "Mint", swatch: 0xEAF5EF, accent: 0x13795B },
];

pub fn theme_index(id: &str) -> usize {
    THEMES.iter().position(|t| t.id == id).unwrap_or(0)
}

/// Unknown ids fall back to following Windows.
pub fn normalize(id: &str) -> &'static str {
    THEMES[theme_index(id)].id
}

/// A custom theme: dark or light base with its own tints and accent.
#[allow(clippy::too_many_arguments)]
fn tinted(base: Palette, bg: u32, card: u32, card_alt: u32, surface: u32, solid: u32, footer: u32, text: u32, secondary: u32, accent: u32, on_accent: u32) -> Palette {
    Palette {
        surface: Rgba(surface, base.surface.1),
        solid: Rgba::solid(solid),
        footer: Rgba::solid(footer),
        text: Rgba::solid(text),
        secondary: Rgba::solid(secondary),
        accent: Rgba::solid(accent),
        title: Rgba::solid(accent),
        title_end: Rgba::solid(accent),
        on_select: Rgba::solid(text),
        bg: Rgba::solid(bg),
        card: Rgba::solid(card),
        card_alt: Rgba::solid(card_alt),
        on_accent: Rgba::solid(on_accent),
        ..base
    }
}

/// The palette for a theme id. `system_dark` decides what "system" means right now.
pub fn resolve(id: &str, system_dark: bool) -> Palette {
    match id {
        "light" => LIGHT,
        "dark" => DARK,
        "midnight" => tinted(DARK, 0x0E1424, 0x172036, 0x131B2E, 0x141B2D, 0x1B2540, 0x10162A, 0xE8EDFF, 0xA9B4D6, 0x7AA2FF, 0x0B1226),
        "forest" => tinted(DARK, 0x101A15, 0x19271F, 0x15211A, 0x15221B, 0x1C2D23, 0x111C16, 0xE6F2EA, 0xA9C2B1, 0x6CCB8F, 0x0B1A12),
        "ember" => tinted(DARK, 0x1E1512, 0x2D211C, 0x281D18, 0x2A1E1A, 0x35261F, 0x231915, 0xFFF1E8, 0xD3B8A8, 0xFF9F6B, 0x2A1408),
        "rose" => tinted(LIGHT, 0xF8EEF1, 0xFFFFFF, 0xFDF8F9, 0xFBF4F6, 0xFFFFFF, 0xF3E8EC, 0x2A1A20, 0x6B5560, 0xC2255C, 0xFFFFFF),
        "ocean" => tinted(LIGHT, 0xEAF3F8, 0xFFFFFF, 0xF8FBFD, 0xF2F8FB, 0xFFFFFF, 0xE6F0F5, 0x12232D, 0x4E6572, 0x0B6FA4, 0xFFFFFF),
        "dusk" => tinted(DARK, 0x1A1426, 0x261D36, 0x211A2F, 0x231B32, 0x2A2040, 0x1D1630, 0xF1EBFF, 0xB9AED6, 0xC49BFF, 0x1A0B33),
        "graphite" => tinted(DARK, 0x17181A, 0x232528, 0x1F2124, 0x1F2124, 0x2A2D31, 0x1A1B1D, 0xECEEF0, 0xA3A9B0, 0x4DD0C8, 0x062624),
        "sand" => tinted(LIGHT, 0xF3EEE4, 0xFFFDF8, 0xFAF6EE, 0xF8F3EA, 0xFFFDF8, 0xEDE6D8, 0x2B2417, 0x6B6252, 0x9A5B13, 0xFFFFFF),
        "mint" => tinted(LIGHT, 0xEAF5EF, 0xFFFFFF, 0xF7FCF9, 0xF1F9F5, 0xFFFFFF, 0xE3F0E8, 0x10261B, 0x4B6557, 0x13795B, 0xFFFFFF),
        _ => palette(system_dark),
    }
}

/// Letter tile colors, picked by a stable hash of the name.
const TILES: [u32; 10] = [
    0x1A73E8, 0xC5221F, 0x8A6100, 0xB3261E, 0x333333, 0x0067C0, 0x137333, 0x6A3FC4, 0x00796B, 0xA64D79,
];

pub fn tile_color(name: &str) -> u32 {
    let mut h: u32 = 2166136261;
    for b in name.bytes() {
        h = (h ^ b as u32).wrapping_mul(16777619);
    }
    TILES[(h as usize) % TILES.len()]
}

pub fn tile_letter(name: &str) -> String {
    name.chars().find(|c| c.is_alphanumeric()).map(|c| c.to_uppercase().collect()).unwrap_or_else(|| "?".into())
}

// Wheel geometry in logical pixels.
pub const WHEEL_DIAMETER: f32 = 420.0;
pub const CENTER_DIAMETER: f32 = 128.0;
pub const INNER_R: f32 = 80.0;
pub const OUTER_R: f32 = 200.0;
pub const ACCENT_ARC_R: f32 = 74.0;
pub const LABEL_R: f32 = 141.0;

/// A thing the wheel can hold. The wheel shows up to `SLOTS` of them.
pub struct Feature {
    pub id: &'static str,
    pub name: &'static str,
    pub hint: &'static str,
}

/// Slices on one page of the wheel, and the most features over all pages.
pub const SLOTS: usize = 8;
pub const MAX_SLOTS: usize = SLOTS * 2;

pub const FEATURES: [Feature; 16] = [
    Feature { id: "search", name: "Search", hint: "Files and recents" },
    Feature { id: "switch", name: "Switch", hint: "Jump to a window" },
    Feature { id: "clipboard", name: "Clipboard", hint: "Recent copies" },
    Feature { id: "screenshot", name: "Screenshot", hint: "Capture an area" },
    Feature { id: "apps", name: "Apps", hint: "Pinned apps" },
    Feature { id: "media", name: "Media", hint: "Volume and mic" },
    Feature { id: "shelf", name: "Shelf", hint: "Move files" },
    Feature { id: "note", name: "Quick note", hint: "Jot one line" },
    Feature { id: "downloads", name: "Downloads", hint: "Latest downloads" },
    Feature { id: "folders", name: "Folders", hint: "Pinned folders" },
    Feature { id: "voice", name: "Voice memo", hint: "Record a memo" },
    Feature { id: "create", name: "Create", hint: "New folder or file" },
    Feature { id: "usage", name: "Usage", hint: "CPU and memory" },
    Feature { id: "stats", name: "Stats", hint: "Time and network" },
    Feature { id: "passwords", name: "Passwords", hint: "Copy one quickly" },
    Feature { id: "customize", name: "Customize", hint: "Folders and icons" },
];

/// The first eight are the page the wheel opens on.
pub const DEFAULT_SLOTS: [&str; MAX_SLOTS] = [
    "search", "switch", "clipboard", "screenshot", "apps", "media", "shelf", "note", "downloads", "create", "folders", "voice", "usage", "stats", "passwords",
    "customize",
];

/// Features added after the wheel got a second page. An older config gets them once.
pub const ADDED_IN_2: [&str; 4] = ["usage", "stats", "passwords", "customize"];

pub fn feature(id: &str) -> Option<&'static Feature> {
    FEATURES.iter().find(|f| f.id == id)
}

/// Keeps known ids once each, in order, up to `MAX_SLOTS`. Nothing left means the defaults.
pub fn normalize_slots(list: &[String]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for id in list {
        if feature(id).is_some() && !out.iter().any(|o| o == id) && out.len() < MAX_SLOTS {
            out.push(id.clone());
        }
    }
    if out.is_empty() {
        out = DEFAULT_SLOTS.iter().map(|s| s.to_string()).collect();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_listed_theme_resolves() {
        for t in THEMES.iter() {
            let p = resolve(t.id, false);
            if t.id != "system" && t.id != "light" && t.id != "dark" {
                assert_eq!(p.accent.0, t.accent, "{}", t.id);
            }
        }
    }

    #[test]
    fn every_look_has_readable_text() {
        fn lum(c: u32) -> f32 {
            let f = |v: u32| {
                let x = v as f32 / 255.0;
                if x <= 0.03928 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * f(c >> 16 & 255) + 0.7152 * f(c >> 8 & 255) + 0.0722 * f(c & 255)
        }
        let ratio = |a: Rgba, b: Rgba| (lum(a.0).max(lum(b.0)) + 0.05) / (lum(a.0).min(lum(b.0)) + 0.05);
        for s in STYLES.iter() {
            let p = look(s.style, "system", false);
            assert_eq!(p.style, s.style, "{}", s.id);
            assert_eq!(style(s.id), s.style);
            assert!(ratio(p.text, p.surface) >= 7.0, "{} text", s.id);
            assert!(ratio(p.secondary, p.surface) >= 4.5, "{} secondary", s.id);
            if s.style.solid_select() {
                assert!(ratio(p.on_select, p.select) >= 4.5, "{} selection", s.id);
            }
        }
        assert_eq!(style("nope"), Style::Eleven);
    }

    #[test]
    fn slots_are_cleaned_up() {
        let l = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(normalize_slots(&l(&["apps", "nope", "apps", "note"])), l(&["apps", "note"]));
        assert_eq!(normalize_slots(&l(&[])).len(), MAX_SLOTS);
        let many: Vec<String> = FEATURES.iter().map(|f| f.id.to_string()).collect();
        assert_eq!(normalize_slots(&many).len(), MAX_SLOTS);
    }

    #[test]
    fn unknown_ids_follow_the_system() {
        assert_eq!(normalize("nope"), "system");
        assert!(resolve("nope", true).dark);
        assert!(!resolve("nope", false).dark);
    }

    #[test]
    fn accents_keep_readable_contrast_on_their_surface() {
        fn lum(c: u32) -> f32 {
            let f = |v: u32| {
                let x = v as f32 / 255.0;
                if x <= 0.03928 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) }
            };
            0.2126 * f(c >> 16 & 255) + 0.7152 * f(c >> 8 & 255) + 0.0722 * f(c & 255)
        }
        for t in THEMES.iter() {
            let p = resolve(t.id, false);
            let (a, b) = (lum(p.accent.0), lum(p.card.0));
            let ratio = (a.max(b) + 0.05) / (a.min(b) + 0.05);
            assert!(ratio >= 3.0, "{} accent contrast {ratio}", t.id);
            let (a, b) = (lum(p.text.0), lum(p.card.0));
            assert!((a.max(b) + 0.05) / (a.min(b) + 0.05) >= 7.0, "{} text contrast", t.id);
        }
    }
}
