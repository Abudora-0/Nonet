//! Colorful icons for the older Windows looks. Windows 11 keeps its line icons. The shapes are
//! drawn once on a 32 unit grid and each look paints them its own way. All of them are original.

use crate::icon::Icon;
use crate::theme::Style;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

#[derive(Clone, Copy)]
enum Tone {
    White,
    Blue,
    Sky,
    Red,
    Yellow,
    Orange,
    Green,
    Brown,
    Silver,
    Dark,
    Purple,
    Steel,
}

use Tone::*;

/// Shapes from back to front. Holes are cut with the even-odd rule.
type Shapes = &'static [(Tone, &'static str)];

/// Every icon there is.
pub const NAMES: [&str; 33] = [
    "search", "switch", "clipboard", "screenshot", "apps", "media", "shelf", "note", "downloads", "folders", "voice", "create", "usage", "stats",
    "passwords", "customize", "general", "wheel", "features", "numpad", "appearance", "file", "text", "image", "clock", "wifi", "battery", "power",
    "disk", "cpu", "memory", "stop", "undo",
];

fn shapes(name: &str) -> Option<Shapes> {
    Some(match name {
        "search" => &[
            (Brown, "M18 21l3-3 10 10-3 3z"),
            (Silver, "M13 2a11 11 0 1 1 0 22a11 11 0 1 1 0-22z"),
            (Sky, "M13 6a7 7 0 1 1 0 14a7 7 0 1 1 0-14z"),
            (White, "M9 11a4 4 0 0 1 4-3v2a2 2 0 0 0-2 2z"),
        ],
        "switch" => &[
            (White, "M10 3h20v19H10z"),
            (Silver, "M10 3h20v5H10z"),
            (White, "M2 11h20v18H2z"),
            (Blue, "M2 11h20v5H2z"),
            (Sky, "M4 18h16v9H4z"),
        ],
        "clipboard" => &[
            (Brown, "M5 4h22v27H5z"),
            (White, "M8 8h16v20H8z"),
            (Silver, "M12 2h8v3h3v5H9V5h3z"),
            (Blue, "M11 14h10v2H11zM11 19h10v2H11zM11 24h6v2h-6z"),
        ],
        "screenshot" => &[
            (Dark, "M11 5h10l2 4H9z"),
            (Silver, "M2 9h28v19H2z"),
            (Dark, "M16 11a8 8 0 1 1 0 16a8 8 0 1 1 0-16z"),
            (Sky, "M16 14a5 5 0 1 1 0 10a5 5 0 1 1 0-10z"),
            (Red, "M4 12h5v3H4z"),
        ],
        "apps" => &[
            (Blue, "M3 3h12v12H3z"),
            (Red, "M23 2a7 7 0 1 1 0 14a7 7 0 1 1 0-14z"),
            (Green, "M9 17l7 13H2z"),
            (Yellow, "M23 16l8 8-8 8-8-8z"),
        ],
        "media" => &[
            (Silver, "M14 2a12 12 0 1 1 0 24a12 12 0 1 1 0-24zM14 11a3 3 0 1 0 0 6a3 3 0 1 0 0-6z"),
            (Sky, "M14 4a10 10 0 0 1 10 10h-6a4 4 0 0 0-4-4z"),
            (Orange, "M16 15l15 8-15 8z"),
        ],
        "shelf" => &[
            (White, "M8 3h16v18H8z"),
            (Blue, "M11 7h10v2H11zM11 11h10v2H11zM11 15h6v2h-6z"),
            (Orange, "M2 17h8l3 4h6l3-4h8v13H2z"),
        ],
        "note" => &[
            (Yellow, "M3 4h22v18l-8 8H3z"),
            (Orange, "M25 22h-8v8z"),
            (Brown, "M7 9h13v2H7zM7 14h11v2H7zM7 19h7v2H7z"),
            (Red, "M17 17l9-12 5 4-9 12-6 3z"),
        ],
        "downloads" => &[
            (Silver, "M2 21h6v4h16v-4h6v10H2z"),
            (Green, "M11 2h10v11h7L16 24 4 13h7z"),
        ],
        "folders" => &[
            (Orange, "M2 5h11l3 4h14v20H2z"),
            (White, "M6 11h20v8H6z"),
            (Yellow, "M2 14h28v16H2z"),
        ],
        "voice" => &[
            (Dark, "M5 14h3a8 8 0 0 0 16 0h3a11 11 0 0 1-9.5 10.9V28H23v3H9v-3h5.5v-3.1A11 11 0 0 1 5 14z"),
            (Silver, "M16 1a6 6 0 0 1 6 6v7a6 6 0 0 1-12 0V7a6 6 0 0 1 6-6z"),
            (Dark, "M10 7h6v2h-6zM10 12h6v2h-6z"),
        ],
        "create" => &[
            (White, "M4 2h14l8 8v20H4z"),
            (Silver, "M18 2v8h8z"),
            (Green, "M22 15a8 8 0 1 1 0 16a8 8 0 1 1 0-16z"),
            (White, "M20 18h4v3h3v4h-3v3h-4v-3h-3v-4h3z"),
        ],
        "usage" => &[
            (Silver, "M1 6h30v22H1z"),
            (White, "M3 8h26v18H3z"),
            (Green, "M6 23a10 10 0 0 1 4-8l3 4a5 5 0 0 0-2 4z"),
            (Yellow, "M11 14a10 10 0 0 1 10 0l-2 4a5 5 0 0 0-6 0z"),
            (Red, "M22 15a10 10 0 0 1 4 8h-5a5 5 0 0 0-2-4z"),
            (Dark, "M14 22l8-10 2 2-6 10z"),
        ],
        "stats" => &[
            (White, "M2 2h28v28H2z"),
            (Blue, "M6 17h5v9H6z"),
            (Green, "M13 7h5v19h-5z"),
            (Orange, "M20 12h5v14h-5z"),
            (Dark, "M4 26h24v2H4z"),
        ],
        "passwords" => &[
            (Yellow, "M14 14h17v4h-2v6h-5v-6h-2v4h-4v-4h-4z"),
            (Yellow, "M9 7a9 9 0 1 1 0 18a9 9 0 1 1 0-18zM7 13a3 3 0 1 0 0 6a3 3 0 1 0 0-6z"),
        ],
        "customize" => &[
            (Brown, "M16 3c8 0 15 5 15 12 0 5-4 6-8 6h-3c-2 0-3 2-2 4 1 3-1 5-4 5C6 30 1 24 1 17S8 3 16 3z"),
            (Red, "M8 10a3 3 0 1 1 0 6a3 3 0 1 1 0-6z"),
            (Blue, "M16 6a3 3 0 1 1 0 6a3 3 0 1 1 0-6z"),
            (Green, "M24 10a3 3 0 1 1 0 6a3 3 0 1 1 0-6z"),
            (Yellow, "M10 19a3 3 0 1 1 0 6a3 3 0 1 1 0-6z"),
        ],
        "general" => &[(Steel, "M13.2 5.4L13.7 1.2L18.3 1.2L18.8 5.4L21.5 6.5L24.8 3.9L28.1 7.2L25.5 10.5L26.6 13.2L30.8 13.7L30.8 18.3L26.6 18.8L25.5 21.5L28.1 24.8L24.8 28.1L21.5 25.5L18.8 26.6L18.3 30.8L13.7 30.8L13.2 26.6L10.5 25.5L7.2 28.1L3.9 24.8L6.5 21.5L5.4 18.8L1.2 18.3L1.2 13.7L5.4 13.2L6.5 10.5L3.9 7.2L7.2 3.9L10.5 6.5zM16 11a5 5 0 1 0 0 10a5 5 0 1 0 0-10z")],
        "wheel" => &[
            (Blue, "M16 1a15 15 0 0 1 15 15h-8a7 7 0 0 0-7-7z"),
            (Green, "M31 16a15 15 0 0 1-15 15v-8a7 7 0 0 0 7-7z"),
            (Yellow, "M16 31A15 15 0 0 1 1 16h8a7 7 0 0 0 7 7z"),
            (Red, "M1 16A15 15 0 0 1 16 1v8a7 7 0 0 0-7 7z"),
            (White, "M16 12a4 4 0 1 1 0 8a4 4 0 1 1 0-8z"),
        ],
        "features" => &[
            (Blue, "M3 3h12v12H3z"),
            (Green, "M3 17h12v12H3z"),
            (Orange, "M17 17h12v12H17z"),
            (Purple, "M20 1h6v5h5v6h-5v5h-6v-5h-5V6h5z"),
        ],
        "numpad" => &[
            (Silver, "M4 1h24v30H4z"),
            (Green, "M7 4h18v6H7z"),
            (White, "M7 13h4v4H7zM14 13h4v4h-4zM21 13h4v4h-4zM7 19h4v4H7zM14 19h4v4h-4zM21 19h4v4h-4z"),
            (Blue, "M7 25h11v4H7z"),
            (Red, "M21 25h4v4h-4z"),
        ],
        "appearance" => &[
            (Silver, "M1 3h30v22H1z"),
            (Sky, "M4 6h24v16H4z"),
            (Yellow, "M22 8a3 3 0 1 1 0 6a3 3 0 1 1 0-6z"),
            (Green, "M4 22l8-10 6 7 4-4 6 7z"),
            (Silver, "M13 25h6v3h5v3H8v-3h5z"),
        ],
        "file" => &[
            (White, "M5 2h15l7 7v21H5z"),
            (Silver, "M20 2v7h7z"),
            (Silver, "M9 13h14v2H9zM9 18h14v2H9zM9 23h10v2H9z"),
        ],
        "text" => &[
            (White, "M5 2h15l7 7v21H5z"),
            (Silver, "M20 2v7h7z"),
            (Blue, "M9 7h7v2H9zM9 13h14v2H9zM9 18h14v2H9zM9 23h10v2H9z"),
        ],
        "image" => &[
            (White, "M1 4h30v24H1z"),
            (Sky, "M4 7h24v18H4z"),
            (Yellow, "M10 9a3 3 0 1 1 0 6a3 3 0 1 1 0-6z"),
            (Green, "M4 25l10-9 5 5 4-7 5 8v3z"),
        ],
        "clock" => &[
            (Blue, "M16 1a15 15 0 1 1 0 30a15 15 0 1 1 0-30z"),
            (White, "M16 5a11 11 0 1 1 0 22a11 11 0 1 1 0-22z"),
            (Dark, "M15 8h3v7h6v3h-9z"),
        ],
        "wifi" => &[(
            Green,
            "M1 11a21 21 0 0 1 30 0l-4 4a15 15 0 0 0-22 0zM7 18a13 13 0 0 1 18 0l-4 4a7 7 0 0 0-10 0zM16 23a4 4 0 1 1 0 8a4 4 0 1 1 0-8z",
        )],
        "battery" => &[
            (Silver, "M1 8h27v16H1z"),
            (Silver, "M28 13h3v6h-3z"),
            (White, "M4 11h21v10H4z"),
            (Green, "M5 12h13v8H5z"),
        ],
        "power" => &[
            (Red, "M16 1a15 15 0 1 1 0 30a15 15 0 1 1 0-30z"),
            (White, "M14 6h4v11h-4zM10 9l3 3a5 5 0 1 0 6 0l3-3a9 9 0 1 1-12 0z"),
        ],
        "disk" => &[
            (Silver, "M4 6h24l3 14H1z"),
            (Dark, "M1 20h30v8H1z"),
            (Green, "M23 23h4v3h-4z"),
        ],
        "cpu" => &[
            (Silver, "M9 1h3v30H9zM15 1h3v30h-3zM21 1h3v30h-3z"),
            (Silver, "M1 9h30v3H1zM1 15h30v3H1zM1 21h30v3H1z"),
            (Dark, "M6 6h20v20H6z"),
            (Sky, "M11 11h10v10H11z"),
        ],
        "memory" => &[
            (Green, "M1 8h30v15H1z"),
            (Dark, "M4 11h6v8H4zM13 11h6v8h-6zM22 11h6v8h-6z"),
            (Yellow, "M3 23h11v3H3zM18 23h11v3H18z"),
        ],
        "stop" => &[(Red, "M16 2a14 14 0 1 1 0 28a14 14 0 1 1 0-28z"), (White, "M11 11h10v10H11z")],
        "undo" => &[(Blue, "M13 3L2 12l11 9v-6h6c4 0 6 2 6 6 0 3-2 5-5 6 7 1 11-4 11-10S26 8 19 8h-6z")],
        _ => return None,
    })
}

fn color(style: Style, tone: Tone) -> u32 {
    // White, Blue, Sky, Red, Yellow, Orange, Green, Brown, Silver, Dark, Purple, Steel.
    let set: [u32; 12] = match style {
        Style::Seven => [0xF4F7FB, 0x2F7FD3, 0x7CC4F0, 0xD6453C, 0xF2C240, 0xEE8B2E, 0x4DA53C, 0xB07C4A, 0xB4BECB, 0x47505C, 0x8A6CC0, 0x929FB0],
        Style::Xp => [0xFDFDF8, 0x1F5FE0, 0x5FB4FF, 0xE2431E, 0xFFCB2F, 0xFF8F1F, 0x38B025, 0xB5732E, 0xC3CCE0, 0x3C4660, 0x8B4FD1, 0x93A0BF],
        // The sixteen colors Windows 95 icons were drawn with.
        Style::Classic => [0xFFFFFF, 0x000080, 0x00FFFF, 0xFF0000, 0xFFFF00, 0x808000, 0x008000, 0x800000, 0xC0C0C0, 0x000000, 0x800080, 0x808080],
        _ => [0xF2F2F2, 0x0078D7, 0x4CC2FF, 0xE74856, 0xFFB900, 0xF7630C, 0x10893E, 0xA0714F, 0xB4BCC4, 0x4A4E54, 0x8764B8, 0x87909A],
    };
    set[tone as usize]
}

fn mix(a: u32, b: u32, t: f32) -> String {
    let c = |shift: u32| (((a >> shift) & 255) as f32 * (1.0 - t) + ((b >> shift) & 255) as f32 * t).round() as u32;
    format!("#{:02X}{:02X}{:02X}", c(16), c(8), c(0))
}

/// The icon as this look paints it.
fn svg(style: Style, shapes: Shapes) -> String {
    let mut defs = String::new();
    let mut body = String::new();
    let path = |d: &str, paint: &str| format!("<path fill-rule=\"evenodd\" d=\"{d}\" {paint}/>");
    if style == Style::Xp {
        for (_, d) in shapes {
            body += &path(d, "fill=\"#000000\" fill-opacity=\"0.22\" transform=\"translate(1.2 1.4)\"");
        }
    }
    if style == Style::Seven {
        defs += "<linearGradient id=\"gloss\" x1=\"0\" y1=\"0\" x2=\"0\" y2=\"1\"><stop offset=\"0\" stop-color=\"#FFFFFF\" stop-opacity=\"0.65\"/>\
                 <stop offset=\"0.48\" stop-color=\"#FFFFFF\" stop-opacity=\"0.2\"/><stop offset=\"0.52\" stop-color=\"#FFFFFF\" stop-opacity=\"0\"/></linearGradient>";
    }
    for (i, &(tone, d)) in shapes.iter().enumerate() {
        let c = color(style, tone);
        match style {
            Style::Seven | Style::Xp => {
                // Aero is lit from above, XP from the top left.
                let x2 = (style == Style::Xp) as u8;
                defs += &format!(
                    "<linearGradient id=\"g{i}\" x1=\"0\" y1=\"0\" x2=\"{x2}\" y2=\"1\"><stop offset=\"0\" stop-color=\"{}\"/>\
                     <stop offset=\"0.55\" stop-color=\"{}\"/><stop offset=\"1\" stop-color=\"{}\"/></linearGradient>",
                    mix(c, 0xFFFFFF, 0.5),
                    mix(c, c, 0.0),
                    mix(c, 0x000000, 0.2),
                );
                let width = if style == Style::Xp { 1.1 } else { 0.8 };
                body += &path(d, &format!("fill=\"url(#g{i})\" stroke=\"{}\" stroke-width=\"{width}\"", mix(c, 0x000000, 0.45)));
                if style == Style::Seven {
                    body += &path(d, "fill=\"url(#gloss)\"");
                }
            }
            // Pale shapes need an edge to show on a light panel.
            _ if style == Style::Ten && matches!(tone, White | Silver) => {
                body += &path(d, &format!("fill=\"{}\" stroke=\"#80868E\" stroke-width=\"1\"", mix(c, c, 0.0)))
            }
            _ => body += &path(d, &format!("fill=\"{}\"", mix(c, c, 0.0))),
        }
    }
    format!("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 32 32\"><defs>{defs}</defs>{body}</svg>")
}

/// Turns a smooth drawing into pixel art: no soft edges, sixteen colors, a black outline.
fn pixelate(icon: &mut Icon) {
    let side = icon.w as usize;
    let palette: Vec<[u8; 3]> = [
        0x000000, 0x800000, 0x008000, 0x808000, 0x000080, 0x800080, 0x008080, 0xC0C0C0, 0x808080, 0xFF0000, 0x00FF00, 0xFFFF00, 0x0000FF, 0xFF00FF,
        0x00FFFF, 0xFFFFFF,
    ]
    .iter()
    .map(|c: &u32| [*c as u8, (*c >> 8) as u8, (*c >> 16) as u8])
    .collect();
    for p in icon.bgra.chunks_exact_mut(4) {
        let a = p[3] as u32;
        if a < 110 {
            p.fill(0);
            continue;
        }
        let straight = [0, 1, 2].map(|i| ((p[i] as u32 * 255) / a).min(255) as i32);
        let far = |c: &[u8; 3]| (0..3).map(|i| (c[i] as i32 - straight[i]).pow(2)).sum::<i32>();
        let near = palette.iter().copied().min_by_key(far).unwrap_or_default();
        p.copy_from_slice(&[near[0], near[1], near[2], 255]);
    }
    let drawn: Vec<bool> = icon.bgra.chunks_exact(4).map(|p| p[3] == 255 && p[..3] != [0, 0, 0]).collect();
    for (i, p) in icon.bgra.chunks_exact_mut(4).enumerate() {
        let (x, y) = (i % side, i / side);
        let beside = (x > 0 && drawn[i - 1]) || (x + 1 < side && drawn[i + 1]) || (y > 0 && drawn[i - side]) || (y + 1 < side && drawn[i + side]);
        if p[3] == 0 && beside {
            p[3] = 255;
        }
    }
}

type Drawn = HashMap<(u8, &'static str, u32), Arc<Icon>>;

/// The icon `name` in this look, `px` pixels a side. None for Windows 11, which uses line icons.
pub fn render(style: Style, name: &str, px: u32) -> Option<Arc<Icon>> {
    static DRAWN: Mutex<Option<Drawn>> = Mutex::new(None);
    if style == Style::Eleven || px == 0 {
        return None;
    }
    let name = NAMES.iter().copied().find(|n| *n == name)?;
    let key = (style as u8, name, px);
    let mut held = DRAWN.lock().ok()?;
    let drawn = held.get_or_insert_with(HashMap::new);
    if let Some(i) = drawn.get(&key) {
        return Some(i.clone());
    }
    let mut icon = crate::svg::raster(svg(style, shapes(name)?).as_bytes(), px)?;
    if style == Style::Classic {
        pixelate(&mut icon);
    }
    let icon = Arc::new(icon);
    drawn.insert(key, icon.clone());
    Some(icon)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_icon_draws_in_every_older_look() {
        for style in [Style::Ten, Style::Seven, Style::Xp, Style::Classic] {
            for name in NAMES {
                let i = render(style, name, 32).unwrap_or_else(|| panic!("{name}"));
                let solid = i.bgra.chunks_exact(4).filter(|p| p[3] == 255).count();
                assert!(solid > 100, "{name} is nearly empty");
            }
        }
        assert!(render(Style::Eleven, "search", 32).is_none());
    }

    #[test]
    fn classic_icons_have_hard_pixels_and_an_outline() {
        let i = render(Style::Classic, "folders", 32).unwrap();
        assert!(i.bgra.chunks_exact(4).all(|p| p[3] == 0 || p[3] == 255));
        assert!(i.bgra.chunks_exact(4).any(|p| p == [0, 0, 0, 255]));
        // Yellow front, in BGRA.
        assert_eq!(&i.bgra[(24 * 32 + 16) * 4..][..4], [0, 255, 255, 255]);
    }
}
