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

#[derive(Clone, Copy, Debug)]
pub struct Palette {
    pub dark: bool,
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
}

pub const LIGHT: Palette = Palette {
    dark: false,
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
};

pub const DARK: Palette = Palette {
    dark: true,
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
};

pub fn palette(dark: bool) -> Palette {
    if dark { DARK } else { LIGHT }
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

pub const SLICES: [(&str, &str); 8] = [
    ("Search", "Files and recents"),
    ("Switch", "Jump to a window"),
    ("Clipboard", "Last 25 copies"),
    ("Screenshot", "Capture an area"),
    ("Apps", "Pinned apps"),
    ("Media", "Volume and mic"),
    ("Shelf", "Move files"),
    ("Quick note", "Jot one line"),
];
