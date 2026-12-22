//! The Usage and Stats panels. Everything is read from Windows on demand while a panel is open,
//! and nothing runs in the background except the screen time counter.

use crate::icons;
use crate::panel::{Content, IconSpec, Row};
use crate::screentime;
use nonet_core::Kind;
use std::cell::RefCell;
use std::collections::HashMap;
use std::time::Instant;
use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, FILETIME, MAX_PATH};
use windows::Win32::NetworkManagement::IpHelper::{FreeMibTable, GetIfTable2, MIB_IF_TABLE2};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::Networking::NetworkListManager::{INetwork, INetworkListManager, NetworkListManager, NLM_ENUM_NETWORK_CONNECTED};
use windows::Win32::Storage::FileSystem::{GetDiskFreeSpaceExW, GetDriveTypeW, GetFileVersionInfoSizeW, GetFileVersionInfoW, GetLogicalDrives, VerQueryValueW};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::ProcessStatus::{GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows::Win32::System::SystemInformation::{GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::{GetProcessTimes, GetSystemTimes, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};

const TOP_APPS: usize = 5;

fn ticks(f: FILETIME) -> u64 {
    (f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64
}

pub fn bytes(n: u64) -> String {
    let b = n as f64;
    const K: f64 = 1024.0;
    match n {
        0..=1023 => format!("{n} B"),
        1024..=1_048_575 => format!("{:.0} KB", b / K),
        1_048_576..=1_073_741_823 => format!("{:.0} MB", b / K / K),
        _ => format!("{:.1} GB", b / K / K / K),
    }
}

pub fn duration(secs: u64) -> String {
    match (secs / 86_400, secs / 3600 % 24, secs / 60 % 60) {
        (0, 0, m) => format!("{m} min"),
        (0, h, m) => format!("{h} h {m} min"),
        (d, h, _) => format!("{d} d {h} h"),
    }
}

/// "msedge.exe" to "Msedge".
pub fn app_name(exe: &str) -> String {
    let file = exe.rsplit(['\\', '/']).next().unwrap_or(exe);
    let stem = file.strip_suffix(".exe").or_else(|| file.strip_suffix(".EXE")).unwrap_or(file);
    let mut c = stem.chars();
    c.next().map(|f| f.to_uppercase().collect::<String>() + c.as_str()).unwrap_or_default()
}

/// The name a program gives itself, such as "Microsoft Edge" for msedge.exe.
fn full_name(path: &str) -> String {
    thread_local! {
        static NAMES: RefCell<HashMap<String, String>> = RefCell::new(HashMap::new());
    }
    if let Some(n) = NAMES.with(|n| n.borrow().get(path).cloned()) {
        return n;
    }
    let name = description(path).filter(|d| (2..=40).contains(&d.trim().chars().count())).unwrap_or_else(|| app_name(path));
    NAMES.with(|n| n.borrow_mut().insert(path.into(), name.clone()));
    name
}

fn description(path: &str) -> Option<String> {
    let wide = crate::util::wide(path);
    let file = PCWSTR(wide.as_ptr());
    unsafe {
        let len = GetFileVersionInfoSizeW(file, None);
        if len == 0 {
            return None;
        }
        let mut data = vec![0u8; len as usize];
        GetFileVersionInfoW(file, None, len, data.as_mut_ptr() as *mut _).ok()?;
        let query = |key: &str| {
            let key = crate::util::wide(key);
            let (mut p, mut n) = (std::ptr::null_mut(), 0u32);
            (VerQueryValueW(data.as_ptr() as *const _, PCWSTR(key.as_ptr()), &mut p, &mut n).as_bool() && n > 0).then_some((p as *const u16, n as usize))
        };
        let (lang, _) = query("\\VarFileInfo\\Translation")?;
        let (a, b) = (lang.read_unaligned(), lang.add(1).read_unaligned());
        let (text, n) = query(&format!("\\StringFileInfo\\{a:04x}{b:04x}\\FileDescription"))?;
        Some(crate::util::from_wide(std::slice::from_raw_parts(text, n)).trim().to_string())
    }
}

fn row(icon: IconSpec, title: String, sub: String, right: String) -> Row {
    Row { icon, title, sub, right, removable: false }
}

fn app_icon(path: &str, name: &str) -> IconSpec {
    IconSpec::Shell { kind: Kind::App, target: path.into(), name: name.into() }
}

struct Proc {
    cpu: u64,
    mem: u64,
    exe: String,
    path: String,
}

/// Times at the previous reading, to work out the share since then.
#[derive(Default)]
struct Sample {
    idle: u64,
    total: u64,
    procs: HashMap<u32, u64>,
}

thread_local! {
    static LAST: RefCell<Option<Sample>> = const { RefCell::new(None) };
    static NET: RefCell<Option<(Instant, u64, u64)>> = const { RefCell::new(None) };
    /// What a click on each row opens.
    static TARGETS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// Forgets the previous reading, for when a panel opens or closes.
pub fn reset() {
    LAST.with(|l| *l.borrow_mut() = None);
    NET.with(|n| *n.borrow_mut() = None);
}

fn processes() -> HashMap<u32, Proc> {
    let mut out = HashMap::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut more = Process32FirstW(snap, &mut e).is_ok();
        while more {
            if let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, e.th32ProcessID) {
                let (mut a, mut b, mut kernel, mut user) = Default::default();
                let mut mem = PROCESS_MEMORY_COUNTERS::default();
                let timed = GetProcessTimes(h, &mut a, &mut b, &mut kernel, &mut user).is_ok();
                let _ = GetProcessMemoryInfo(h, &mut mem, size_of::<PROCESS_MEMORY_COUNTERS>() as u32);
                if timed {
                    let mut buf = [0u16; MAX_PATH as usize * 2];
                    let mut len = buf.len() as u32;
                    let named = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len).is_ok();
                    let path = if named { String::from_utf16_lossy(&buf[..len as usize]) } else { String::new() };
                    out.insert(e.th32ProcessID, Proc { cpu: ticks(kernel) + ticks(user), mem: mem.WorkingSetSize as u64, exe: crate::util::from_wide(&e.szExeFile), path });
                }
                let _ = CloseHandle(h);
            }
            more = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    out
}

fn drives() -> Vec<(String, u64, u64)> {
    const FIXED: u32 = 3;
    let mask = unsafe { GetLogicalDrives() };
    (0..26u32)
        .filter(|i| mask & 1 << i != 0)
        .filter_map(|i| {
            let root = format!("{}:\\", (b'A' + i as u8) as char);
            let wide = crate::util::wide(&root);
            let (mut free, mut total) = (0u64, 0u64);
            unsafe {
                if GetDriveTypeW(PCWSTR(wide.as_ptr())) != FIXED {
                    return None;
                }
                GetDiskFreeSpaceExW(PCWSTR(wide.as_ptr()), None, Some(&mut total), Some(&mut free)).ok()?;
            }
            (total > 0).then_some((root, free, total))
        })
        .collect()
}

pub fn usage() -> Content {
    let (mut idle, mut kernel, mut user) = Default::default();
    let _ = unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)) };
    let (idle, total) = (ticks(idle), ticks(kernel) + ticks(user));
    let procs = processes();
    let last = LAST.with(|l| l.borrow_mut().replace(Sample { idle, total, procs: procs.iter().map(|(k, p)| (*k, p.cpu)).collect() }));
    let span = last.as_ref().map(|l| total.saturating_sub(l.total)).filter(|s| *s > 0);

    let (mut rows, mut bars, mut targets) = (Vec::new(), Vec::new(), Vec::new());
    let mut add = |r: Row, bar: f32, target: &str| {
        rows.push(r);
        bars.push(bar);
        targets.push(target.to_string());
    };
    let cpu = span.map(|s| 1.0 - last.as_ref().map(|l| idle.saturating_sub(l.idle)).unwrap_or(0) as f32 / s as f32);
    add(
        row(IconSpec::Glyph(icons::CPU), "Processor".into(), String::new(), cpu.map(|c| format!("{:.0}%", c * 100.0)).unwrap_or_else(|| "...".into())),
        cpu.unwrap_or(0.0),
        "taskmgr.exe",
    );
    let mut mem = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    if unsafe { GlobalMemoryStatusEx(&mut mem) }.is_ok() {
        let used = mem.ullTotalPhys - mem.ullAvailPhys;
        add(
            row(IconSpec::Glyph(icons::MEMORY), format!("Memory, {} of {}", bytes(used), bytes(mem.ullTotalPhys)), String::new(), format!("{}%", mem.dwMemoryLoad)),
            mem.dwMemoryLoad as f32 / 100.0,
            "taskmgr.exe",
        );
    }
    for (root, free, size) in drives() {
        let full = 1.0 - free as f32 / size as f32;
        add(row(IconSpec::Glyph(icons::DISK), format!("Drive {}, {} free", &root[..1], bytes(free)), String::new(), format!("{:.0}%", full * 100.0)), full, &root);
    }

    // One line per program: a browser is dozens of processes.
    let mut apps: HashMap<&str, (u64, u64, &str)> = HashMap::new();
    for (pid, p) in &procs {
        let spent = last.as_ref().and_then(|l| l.procs.get(pid)).map(|before| p.cpu.saturating_sub(*before)).unwrap_or(0);
        let a = apps.entry(p.exe.as_str()).or_insert((0, 0, p.path.as_str()));
        a.0 += p.mem;
        a.1 += spent;
    }
    let mut apps: Vec<_> = apps.into_iter().filter(|(_, a)| !a.2.is_empty()).collect();
    apps.sort_by(|a, b| b.1 .0.cmp(&a.1 .0));
    for (_, (mem, spent, path)) in apps.into_iter().take(TOP_APPS) {
        let share = span.map(|s| spent as f32 / s as f32 * 100.0).unwrap_or(0.0);
        let name = full_name(path);
        add(row(app_icon(path, &name), name.clone(), format!("{share:.0}% of the processor"), bytes(mem)), -1.0, "taskmgr.exe");
    }
    TARGETS.with(|t| *t.borrow_mut() = targets);
    Content { title: "Usage".into(), meta: "Live".into(), rows, bars, footer: "Top programs by memory. Click for Task Manager.".into(), ..Default::default() }
}

/// Bytes received and sent by the real adapters since they came up.
fn traffic() -> (u64, u64) {
    let (mut down, mut up) = (0, 0);
    unsafe {
        let mut table: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
        if GetIfTable2(&mut table).is_err() || table.is_null() {
            return (0, 0);
        }
        let list = std::slice::from_raw_parts((*table).Table.as_ptr(), (*table).NumEntries as usize);
        // Bit 0 marks hardware. Filters and virtual switches would count the same bytes again.
        for i in list.iter().filter(|i| i.InterfaceAndOperStatusFlags._bitfield & 1 != 0 && i.OperStatus == IfOperStatusUp) {
            down += i.InOctets;
            up += i.OutOctets;
        }
        FreeMibTable(table as *const _);
    }
    (down, up)
}

/// The names of the networks this PC is on. For Wi-Fi that is the name of the Wi-Fi.
fn networks() -> Vec<String> {
    let mut out = Vec::new();
    unsafe {
        let Ok(m) = CoCreateInstance::<_, INetworkListManager>(&NetworkListManager, None, CLSCTX_ALL) else { return out };
        let Ok(list) = m.GetNetworks(NLM_ENUM_NETWORK_CONNECTED) else { return out };
        loop {
            let mut one: [Option<INetwork>; 1] = [None];
            let mut n = 0;
            if list.Next(&mut one, Some(&mut n)).is_err() || n == 0 {
                break;
            }
            if let Some(name) = one[0].take().and_then(|x| x.GetName().ok()) {
                out.push(String::from_utf16_lossy(&name));
            }
        }
    }
    out
}

pub fn stats() -> Content {
    let (mut rows, mut bars, mut targets) = (Vec::new(), Vec::new(), Vec::new());
    let mut add = |r: Row, bar: f32, target: &str| {
        rows.push(r);
        bars.push(bar);
        targets.push(target.to_string());
    };
    let today = screentime::today();
    let total: u32 = today.iter().map(|a| a.minutes).sum();
    let week = screentime::average().map(|m| format!("{} a day on average", duration(m as u64 * 60))).unwrap_or_else(|| "Counting starts today".into());
    add(row(IconSpec::Glyph(icons::CLOCK), "Screen time today".into(), week, duration(total as u64 * 60)), -1.0, "");
    let most = today.first().map(|a| a.minutes).unwrap_or(1).max(1);
    for a in today.iter().take(4) {
        let name = full_name(&a.path);
        add(row(app_icon(&a.path, &name), name.clone(), String::new(), duration(a.minutes as u64 * 60)), a.minutes as f32 / most as f32, "");
    }

    let (down, up) = traffic();
    let now = Instant::now();
    let before = NET.with(|n| n.borrow_mut().replace((now, down, up)));
    let speed = before.filter(|b| now.duration_since(b.0).as_millis() >= 200).map(|(t, d, u)| {
        let secs = now.duration_since(t).as_secs_f64();
        (((down.saturating_sub(d)) as f64 / secs) as u64, ((up.saturating_sub(u)) as f64 / secs) as u64)
    });
    let names = networks();
    let sub = match speed {
        Some((d, u)) => format!("Down {}/s, up {}/s", bytes(d), bytes(u)),
        None => "Measuring the speed".into(),
    };
    let title = if names.is_empty() { "Not connected".to_string() } else { names.join(", ") };
    add(row(IconSpec::Glyph(icons::WIFI), title, sub, String::new()), -1.0, "ms-settings:network-status");
    add(row(IconSpec::Glyph(icons::DOWNLOADS), "Data since it connected".into(), format!("{} sent", bytes(up)), bytes(down)), -1.0, "ms-settings:datausage");

    let mut p = SYSTEM_POWER_STATUS::default();
    if unsafe { GetSystemPowerStatus(&mut p) }.is_ok() && p.BatteryFlag & 128 == 0 && p.BatteryLifePercent <= 100 {
        let sub = if p.ACLineStatus == 1 {
            "Plugged in".to_string()
        } else if p.BatteryLifeTime != u32::MAX {
            format!("About {} left", duration(p.BatteryLifeTime as u64))
        } else {
            "On battery".to_string()
        };
        add(row(IconSpec::Glyph(icons::BATTERY), format!("Battery, {}", sub.to_lowercase()), String::new(), format!("{}%", p.BatteryLifePercent)), p.BatteryLifePercent as f32 / 100.0, "ms-settings:batterysaver");
    }
    let up = unsafe { GetTickCount64() } / 1000;
    add(row(IconSpec::Glyph(icons::POWER), "On since the last start".into(), "Sleep counts too".into(), duration(up)), -1.0, "");
    TARGETS.with(|t| *t.borrow_mut() = targets);
    Content { title: "Stats".into(), meta: "Today".into(), rows, bars, footer: "Screen time stays on this PC.".into(), ..Default::default() }
}

/// What a click on a row opens, or an empty text.
pub fn target(idx: usize) -> String {
    TARGETS.with(|t| t.borrow().get(idx).cloned().unwrap_or_default())
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_read_well() {
        assert_eq!((bytes(500), bytes(2048), bytes(5 << 30)), ("500 B".into(), "2 KB".into(), "5.0 GB".into()));
        assert_eq!((duration(59), duration(3 * 3600 + 120), duration(90_000)), ("0 min".into(), "3 h 2 min".into(), "1 d 1 h".into()));
        assert_eq!(app_name(r"C:\x\chrome.exe"), "Chrome");
    }

    #[test]
    fn usage_reads_this_pc() {
        reset();
        assert!(usage().rows.len() >= 4);
        std::thread::sleep(std::time::Duration::from_millis(300));
        let t = Instant::now();
        let c = usage();
        println!("usage took {} ms", t.elapsed().as_millis());
        for r in &c.rows {
            println!("{} | {} | {}", r.title, r.sub, r.right);
        }
        assert!(c.rows[0].right.ends_with('%'));
        assert_eq!(c.rows.len(), c.bars.len());
    }
}
