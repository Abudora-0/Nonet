//! The online icon library behind the Icons page: three free collections, served by jsDelivr.
//! Their lists are downloaded once a week and searched on this PC, so what you type is never
//! sent anywhere. Only the pictures shown are fetched.

use crate::http;
use nonet_core::customize::Picture;
use nonet_core::{svg, theme};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

const DASHBOARD: &str = "/gh/homarr-labs/dashboard-icons@main";
const BRANDS: &str = "/npm/simple-icons@16";
const SYMBOLS: &str = "/npm/lucide-static@1";
/// A list older than this is read again.
const FRESH: std::time::Duration = std::time::Duration::from_secs(7 * 24 * 3600);

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Source {
    /// Full color app logos (Dashboard Icons, Apache 2.0), read as PNG.
    App,
    /// One color brand marks (Simple Icons, CC0).
    Brand { color: u32 },
    /// Line symbols (Lucide, ISC).
    Symbol,
}

#[derive(Clone)]
pub struct Entry {
    pub source: Source,
    id: String,
    pub title: String,
    /// The title and other names, lowercase letters and digits only.
    keys: Vec<String>,
    words: Vec<String>,
    tags: Vec<String>,
}

impl Entry {
    fn new(source: Source, id: &str, title: String, aliases: &[String], tags: Vec<String>) -> Option<Entry> {
        // Ids become part of an address, so only plain file names are accepted.
        if id.is_empty() || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b)) || id.contains("..") {
            return None;
        }
        let names = || std::iter::once(&title).chain(aliases);
        let keys = names().map(|n| squash(n)).filter(|k| !k.is_empty()).collect();
        let mut words: Vec<String> = names().flat_map(|n| split(n)).collect();
        words.extend(split(id));
        words.sort();
        words.dedup();
        Some(Entry { source, id: id.to_string(), title, keys, words, tags })
    }

    fn path(&self) -> String {
        let id = &self.id;
        match self.source {
            Source::App => format!("{DASHBOARD}/png/{id}.png"),
            Source::Brand { .. } => format!("{BRANDS}/icons/{id}.svg"),
            Source::Symbol => format!("{SYMBOLS}/icons/{id}.svg"),
        }
    }

    pub fn collection(&self) -> &'static str {
        match self.source {
            Source::App => "App logo",
            Source::Brand { .. } => "Brand mark",
            Source::Symbol => "Symbol",
        }
    }
}

fn split(s: &str) -> Vec<String> {
    s.split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_lowercase).collect()
}

fn squash(s: &str) -> String {
    split(s).concat()
}

fn titled(id: &str) -> String {
    let words: Vec<String> = id
        .split(['-', '_'])
        .map(|w| {
            let mut c = w.chars();
            c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
        })
        .collect();
    words.join(" ")
}

fn parse_apps(json: &[u8]) -> Vec<Entry> {
    let Ok(v) = serde_json::from_slice::<serde_json::Value>(json) else { return Vec::new() };
    let files = v["png"].as_array().map(Vec::as_slice).unwrap_or_default();
    files
        .iter()
        .filter_map(|f| f.as_str()?.strip_suffix(".png"))
        .filter_map(|id| Entry::new(Source::App, id, titled(id), &[], Vec::new()))
        .collect()
}

fn parse_brands(json: &[u8]) -> Vec<Entry> {
    let Ok(v) = serde_json::from_slice::<serde_json::Value>(json) else { return Vec::new() };
    let list = v.as_array().or_else(|| v["icons"].as_array()).map(Vec::as_slice).unwrap_or_default();
    list.iter()
        .filter_map(|b| {
            let color = u32::from_str_radix(b["hex"].as_str()?, 16).ok()?;
            let aliases: Vec<String> = b["aliases"]["aka"].as_array().map(|a| a.iter().filter_map(|n| n.as_str().map(String::from)).collect()).unwrap_or_default();
            Entry::new(Source::Brand { color }, b["slug"].as_str()?, b["title"].as_str()?.to_string(), &aliases, Vec::new())
        })
        .collect()
}

fn parse_symbols(json: &[u8]) -> Vec<Entry> {
    let Ok(map) = serde_json::from_slice::<HashMap<String, Vec<String>>>(json) else { return Vec::new() };
    let mut list: Vec<Entry> = map
        .into_iter()
        .filter_map(|(id, tags)| {
            let tags = tags.iter().flat_map(|t| split(t)).collect();
            Entry::new(Source::Symbol, &id, titled(&id), &[], tags)
        })
        .collect();
    list.sort_by(|a, b| a.id.cmp(&b.id));
    list
}

/// A word found on more names than this says little about which app is meant.
const COMMON: usize = 25;

/// How well an entry answers the query. Zero means not at all. Each word comes with what a full
/// match of it is worth.
fn score(e: &Entry, whole: &str, words: &[(String, u32)]) -> u32 {
    let mut s = 0;
    for key in &e.keys {
        let fit = if key == whole {
            200
        } else if whole.len() >= 3 && key.starts_with(whole) {
            110
        } else if key.len() >= 4 && whole.starts_with(key.as_str()) {
            90
        } else if whole.len() >= 4 && key.contains(whole) {
            60
        } else {
            0
        };
        s = s.max(fit);
    }
    let mut matched = 0;
    for (w, worth) in words {
        let hit = if e.words.contains(w) {
            *worth
        } else if w.len() >= 3 && e.words.iter().any(|x| x.starts_with(w.as_str())) {
            worth / 2
        } else if e.tags.contains(w) {
            12
        } else {
            0
        };
        matched += (hit > 0) as usize;
        s += hit;
    }
    if s > 0 && matched == words.len() {
        s += 10;
    }
    // A logo with the name spelled out is unreadable at icon size.
    if e.id.ends_with("wordmark") || e.id.contains("-wordmark-") {
        s = s.saturating_sub(40).max(s.min(1));
    }
    match e.source {
        _ if s == 0 => 0,
        Source::App => s + 6,
        Source::Brand { .. } => s + 3,
        Source::Symbol => s,
    }
}

/// The best matches, best first. A folder is named for what is in it, so its symbols lead.
pub fn search<'a>(list: &'a [Entry], query: &str, limit: usize, folder: bool) -> Vec<&'a Entry> {
    // Words that are on many names and say nothing about which app is meant.
    const EMPTY: [&str; 7] = ["app", "the", "for", "and", "x64", "x86", "shortcut"];
    let words: Vec<String> = split(query).into_iter().filter(|w| !EMPTY.contains(&w.as_str()) && w.chars().count() > 1).collect();
    let whole = squash(query);
    if whole.is_empty() {
        return Vec::new();
    }
    let words: Vec<(String, u32)> = words
        .into_iter()
        .map(|w| {
            let common = list.iter().filter(|e| e.words.contains(&w)).take(COMMON + 1).count() > COMMON;
            (w, if common { 14 } else { 30 })
        })
        .collect();
    let mut found: Vec<(u32, &Entry)> = list.iter().map(|e| (score(e, &whole, &words), e)).filter(|(s, _)| *s > 0).collect();
    found.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.title.len().cmp(&b.1.title.len())).then_with(|| a.1.title.cmp(&b.1.title)));
    if folder {
        let (mut symbols, others): (Vec<_>, Vec<_>) = found.into_iter().partition(|(_, e)| e.source == Source::Symbol);
        symbols.truncate(limit * 2 / 3);
        symbols.extend(others);
        found = symbols;
    }
    found.truncate(limit);
    found.into_iter().map(|(_, e)| e).collect()
}

static INDEX: Mutex<Option<Arc<Vec<Entry>>>> = Mutex::new(None);
static FILES: Mutex<Option<HashMap<String, Arc<Vec<u8>>>>> = Mutex::new(None);

/// A list from the cache folder when it is recent, otherwise from the library. An old copy is
/// better than nothing when there is no connection.
fn list(name: &str, path: &str) -> Result<Vec<u8>, String> {
    let file = nonet_core::paths::data_dir().join("cache").join(name);
    let age = std::fs::metadata(&file).and_then(|m| m.modified()).ok().and_then(|t| t.elapsed().ok());
    if age.is_some_and(|a| a < FRESH) {
        if let Ok(b) = std::fs::read(&file) {
            return Ok(b);
        }
    }
    match http::get(path) {
        Ok(b) => {
            if let Some(dir) = file.parent() {
                let _ = std::fs::create_dir_all(dir);
                let _ = std::fs::write(&file, &b);
            }
            Ok(b)
        }
        Err(e) => std::fs::read(&file).map_err(|_| e),
    }
}

/// Everything in the library. Reads the lists the first time, so call it from a worker thread.
pub fn index() -> Result<Arc<Vec<Entry>>, String> {
    let mut held = INDEX.lock().unwrap();
    if let Some(i) = held.as_ref() {
        return Ok(i.clone());
    }
    let mut all = parse_apps(&list("apps.json", &format!("{DASHBOARD}/tree.json"))?);
    all.extend(parse_brands(&list("brands.json", &format!("{BRANDS}/data/simple-icons.json"))?));
    all.extend(parse_symbols(&list("symbols.json", &format!("{SYMBOLS}/tags.json"))?));
    if all.is_empty() {
        return Err("The icon library could not be read.".into());
    }
    let all = Arc::new(all);
    *held = Some(all.clone());
    Ok(all)
}

/// The file of one icon. Kept in memory while the window is open.
fn file(e: &Entry) -> Result<Arc<Vec<u8>>, String> {
    let path = e.path();
    if let Some(b) = FILES.lock().unwrap().as_ref().and_then(|f| f.get(&path)) {
        return Ok(b.clone());
    }
    let bytes = Arc::new(http::get(&path)?);
    FILES.lock().unwrap().get_or_insert_with(HashMap::new).insert(path, bytes.clone());
    Ok(bytes)
}

fn hex(rgb: u32) -> String {
    format!("#{rgb:06X}")
}

/// Black on pale colors, white on the rest.
fn ink_on(rgb: u32) -> u32 {
    let l = 0.299 * ((rgb >> 16) & 255) as f32 + 0.587 * ((rgb >> 8) & 255) as f32 + 0.114 * (rgb & 255) as f32;
    if l > 170.0 {
        0x1A1A1A
    } else {
        0xFFFFFF
    }
}

/// Draws the one color collections. With `bare` the mark is drawn alone in that color, for the
/// front of a folder; otherwise it sits on a rounded tile like an app icon.
fn dressed(source: Source, id: &str, svg: &[u8], bare: Option<u32>) -> Option<String> {
    let svg = std::str::from_utf8(svg).ok()?;
    let open = svg.find("<svg")?;
    let inner = &svg[open + svg[open..].find('>')? + 1..svg.rfind("</svg>")?];
    let (tile, symbol) = match source {
        Source::Brand { color } => (color, false),
        _ => (theme::tile_color(id), true),
    };
    let ink = hex(bare.unwrap_or_else(|| ink_on(tile)));
    let paint = if symbol {
        format!("fill=\"none\" stroke=\"{ink}\" stroke-width=\"2\" stroke-linecap=\"round\" stroke-linejoin=\"round\"")
    } else {
        format!("fill=\"{ink}\"")
    };
    let body = match bare {
        Some(_) => format!("<g {paint}>{inner}</g>"),
        None => format!("<rect width=\"24\" height=\"24\" rx=\"5\" fill=\"{}\"/><g transform=\"translate(4.8 4.8) scale(0.6)\" {paint}>{inner}</g>", hex(tile)),
    };
    Some(format!("<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 24 24\">{body}</svg>"))
}

fn read_png(data: &[u8]) -> Option<Picture> {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(data));
    decoder.set_transformations(png::Transformations::normalize_to_color8() | png::Transformations::ALPHA);
    let mut reader = decoder.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()?];
    let info = reader.next_frame(&mut buf).ok()?;
    if info.width > 2048 || info.height > 2048 {
        return None;
    }
    buf.truncate(info.buffer_size());
    let rgba = match info.color_type {
        png::ColorType::Rgba => buf,
        png::ColorType::GrayscaleAlpha => buf.chunks_exact(2).flat_map(|p| [p[0], p[0], p[0], p[1]]).collect(),
        _ => return None,
    };
    Picture::from_rgba(info.width, info.height, &rgba)
}

/// Downloads an icon and draws it. `bare` asks for the mark alone in that color.
pub fn picture(e: &Entry, bare: Option<u32>) -> Result<Picture, String> {
    let data = file(e)?;
    let drawn = match e.source {
        Source::App => read_png(&data),
        _ => dressed(e.source, &e.id, &data, bare).and_then(|s| svg::draw(s.as_bytes(), 256)),
    };
    drawn.ok_or_else(|| "That icon could not be drawn.".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> Vec<Entry> {
        let mut all = parse_apps(br#"{"png":["visual-studio.png","visual-studio-code.png","google-chrome.png","../x.png"],"svg":["google-chrome.svg"],"webp":[]}"#);
        all.extend(parse_brands(br#"[{"title":"Google Chrome","slug":"googlechrome","hex":"4285F4"},{"title":"Discord","slug":"discord","hex":"5865F2"}]"#));
        all.extend(parse_symbols(br#"{"briefcase":["work","business"],"music":["song"]}"#));
        all
    }

    fn titles<'a>(all: &'a [Entry], q: &str) -> Vec<(&'a str, &'static str)> {
        search(all, q, 10, false).iter().map(|e| (e.title.as_str(), e.collection())).collect()
    }

    #[test]
    fn the_exact_app_comes_first_and_full_color_before_one_color() {
        let all = sample();
        assert_eq!(titles(&all, "Visual Studio Code")[0], ("Visual Studio Code", "App logo"));
        assert_eq!(titles(&all, "Google Chrome")[..2], [("Google Chrome", "App logo"), ("Google Chrome", "Brand mark")]);
        assert_eq!(titles(&all, "work"), [("Briefcase", "Symbol")]);
        assert!(titles(&all, "zzzz").is_empty() && titles(&all, " ").is_empty());
        assert_eq!(search(&all, "music", 10, true)[0].collection(), "Symbol");
    }

    #[test]
    fn addresses_stay_inside_the_collections() {
        let all = sample();
        assert!(all.iter().all(|e| !e.path().contains("..")));
        assert_eq!(search(&all, "google chrome", 1, false)[0].path(), "/gh/homarr-labs/dashboard-icons@main/png/google-chrome.png");
    }

    /// Goes online and uses its own data folder under the temp folder, which is left to look at.
    #[test]
    #[ignore = "needs the network, and changes APPDATA for the process"]
    fn library_icons_reach_folders() {
        use nonet_core::customize;
        let work = std::env::temp_dir().join("nonet-library-test");
        let _ = std::fs::remove_dir_all(&work);
        std::fs::create_dir_all(work.join("data")).unwrap();
        std::env::set_var("APPDATA", work.join("data"));
        let all = index().unwrap();
        let first = |q: &str, symbol: bool| search(&all, q, 36, false).into_iter().find(|e| (e.source == Source::Symbol) == symbol).unwrap().clone();
        for (name, q, symbol, color) in [("Code", "visual studio code", false, None), ("Work", "briefcase", true, None), ("Music", "music", true, Some(0x3B82F6))] {
            let dir = work.join(name);
            std::fs::create_dir_all(&dir).unwrap();
            let bare = Some(if color.is_some() { 0xFFFFFF } else { 0x7A5200 });
            let mark = picture(&first(q, symbol), bare).unwrap();
            customize::use_picture(&dir, &customize::folder_with(&mark, color).unwrap()).unwrap();
            assert!(customize::is_changed(&dir));
        }
        // A plain logo, a brand mark and a symbol tile all draw too.
        let logo = all.iter().find(|e| e.source == Source::App).unwrap();
        let brand = all.iter().find(|e| e.title == "Discord" && matches!(e.source, Source::Brand { .. })).unwrap();
        for e in [logo, brand, &first("camera", true)] {
            let pic = picture(e, None).unwrap();
            std::fs::write(work.join(format!("{}.ico", e.title)), pic.to_ico()).unwrap();
        }
        customize::restore(&work.join("Code")).unwrap();
        assert!(!customize::is_changed(&work.join("Code")));
        println!("{}", work.display());
    }

    #[test]
    fn marks_are_drawn_on_a_tile_or_alone() {
        let lucide = br#"<!-- x --><svg class="lucide" width="24" height="24" viewBox="0 0 24 24"><path d="M4 12h16"/></svg>"#;
        let tile = svg::draw(dressed(Source::Symbol, "minus", lucide, None).unwrap().as_bytes(), 64).unwrap();
        let bare = svg::draw(dressed(Source::Symbol, "minus", lucide, Some(0xFF0000)).unwrap().as_bytes(), 64).unwrap();
        assert_eq!(&bare.rgba[(128 * bare.size + 128) as usize * 4..][..3], [255, 0, 0]);
        let alpha = |p: &Picture, x: u32, y: u32| p.rgba[((y * p.size + x) * 4 + 3) as usize];
        assert_eq!((alpha(&tile, 128, 30), alpha(&tile, 1, 1)), (255, 0));
        assert_eq!((alpha(&bare, 128, 30), alpha(&bare, 128, 128)), (0, 255));
        assert_eq!(ink_on(0xF7DF1E), 0x1A1A1A);
    }
}
