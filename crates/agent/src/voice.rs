//! Voice memo: records the default microphone to a WAV file in the data folder. The recorder is a
//! thread that only exists while a memo is being recorded, so nothing runs when idle.

use crate::icons;
use crate::panel::{Content, IconSpec, Row};
use std::io::{Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::Mutex;
use std::time::SystemTime;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Media::Audio::{
    waveInAddBuffer, waveInClose, waveInOpen, waveInPrepareHeader, waveInReset, waveInStart, waveInStop, waveInUnprepareHeader, CALLBACK_EVENT,
    HWAVEIN, WAVEFORMATEX, WAVEHDR, WAVE_FORMAT_PCM, WAVE_MAPPER,
};
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};

const RATE: u32 = 16_000;
/// 50 ms each, so the level meter follows the voice.
const BUFFERS: usize = 12;
const BUFFER_BYTES: usize = 1_600;
const BYTES_PER_SECOND: u64 = RATE as u64 * 2;
/// The file header is brought up to date this often, so a crash loses little.
const HEADER_EVERY: u64 = BYTES_PER_SECOND * 5;
/// A memo stops by itself after this long.
const MAX_SECONDS: u64 = 3600;
const SHOWN: usize = 15;
const WHDR_DONE: u32 = 1;

static STOP: AtomicBool = AtomicBool::new(false);
static PAUSED: AtomicBool = AtomicBool::new(false);
static WRITTEN: AtomicU64 = AtomicU64::new(0);
/// Loudness of the latest buffers, 0 to 1, oldest first.
static LEVELS: Mutex<VecDeque<f32>> = Mutex::new(VecDeque::new());
const LEVELS_KEPT: usize = 32;
static STATE: Mutex<Option<Recording>> = Mutex::new(None);

struct Recording {
    path: PathBuf,
    worker: std::thread::JoinHandle<()>,
}

pub fn folder() -> PathBuf {
    crate::app::with(|a| a.cfg.memo_folder()).unwrap_or_else(|| nonet_core::paths::data_dir().join("recordings"))
}

/// Length of the memo so far. Pauses do not count.
pub fn elapsed_ms() -> Option<u64> {
    is_recording().then(|| WRITTEN.load(SeqCst) * 1000 / BYTES_PER_SECOND)
}

pub fn paused() -> bool {
    PAUSED.load(SeqCst)
}

pub fn set_paused(on: bool) {
    PAUSED.store(on, SeqCst);
    if let Ok(mut l) = LEVELS.lock() {
        l.clear();
    }
    crate::trace!("voice paused {on}");
}

pub fn levels() -> Vec<f32> {
    LEVELS.lock().map(|l| l.iter().copied().collect()).unwrap_or_default()
}

/// Loudness of 16 bit samples on a curve that shows quiet speech too.
fn level(pcm: &[u8]) -> f32 {
    let n = (pcm.len() / 2).max(1) as f32;
    let sum: f32 = pcm.chunks_exact(2).map(|b| (i16::from_le_bytes([b[0], b[1]]) as f32 / 32768.0).powi(2)).sum();
    ((sum / n).sqrt() * 4.0).sqrt().min(1.0)
}

/// True when the recorder stopped by itself, at the time limit or on a device error.
pub fn finished() -> bool {
    STATE.lock().ok().and_then(|s| s.as_ref().map(|r| r.worker.is_finished())).unwrap_or(false)
}

pub fn is_recording() -> bool {
    STATE.lock().map(|s| s.is_some()).unwrap_or(false)
}

fn seconds(bytes: u64) -> String {
    let s = bytes.saturating_sub(44) / (RATE as u64 * 2);
    format!("{}:{:02}", s / 60, s % 60)
}

fn wav_header(data_len: u32) -> [u8; 44] {
    let mut h = [0u8; 44];
    h[0..4].copy_from_slice(b"RIFF");
    h[4..8].copy_from_slice(&(36 + data_len).to_le_bytes());
    h[8..16].copy_from_slice(b"WAVEfmt ");
    h[16..20].copy_from_slice(&16u32.to_le_bytes());
    h[20..22].copy_from_slice(&1u16.to_le_bytes());
    h[22..24].copy_from_slice(&1u16.to_le_bytes());
    h[24..28].copy_from_slice(&RATE.to_le_bytes());
    h[28..32].copy_from_slice(&(RATE * 2).to_le_bytes());
    h[32..34].copy_from_slice(&2u16.to_le_bytes());
    h[34..36].copy_from_slice(&16u16.to_le_bytes());
    h[36..40].copy_from_slice(b"data");
    h[40..44].copy_from_slice(&data_len.to_le_bytes());
    h
}

fn new_path() -> PathBuf {
    let t = unsafe { GetLocalTime() };
    let stem = format!("Memo {:04}-{:02}-{:02} {:02}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond);
    folder().join(format!("{stem}.wav"))
}

/// Records until STOP is set. The file is valid on return, or an error says why not.
fn record(path: &Path, opened: &std::sync::mpsc::Sender<Result<(), String>>) {
    unsafe {
        let fmt = WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_PCM as u16,
            nChannels: 1,
            nSamplesPerSec: RATE,
            nAvgBytesPerSec: RATE * 2,
            nBlockAlign: 2,
            wBitsPerSample: 16,
            cbSize: 0,
        };
        let Ok(event) = CreateEventW(None, false, false, None) else {
            let _ = opened.send(Err("Could not start the recorder.".into()));
            return;
        };
        let mut dev = HWAVEIN::default();
        if waveInOpen(Some(&mut dev), WAVE_MAPPER, &fmt, Some(event.0 as usize), Some(0), CALLBACK_EVENT) != 0 {
            let _ = CloseHandle(event);
            let _ = opened.send(Err("No microphone found, or Windows blocks access to it.".into()));
            return;
        }
        let file = std::fs::create_dir_all(path.parent().unwrap_or(Path::new("."))).and_then(|_| std::fs::File::create(path));
        let Ok(mut file) = file else {
            let _ = waveInClose(dev);
            let _ = CloseHandle(event);
            let _ = opened.send(Err("Could not create the recording file.".into()));
            return;
        };
        let _ = file.write_all(&wav_header(0));

        let mut data: Vec<Vec<u8>> = (0..BUFFERS).map(|_| vec![0u8; BUFFER_BYTES]).collect();
        let mut hdrs: Vec<Box<WAVEHDR>> = Vec::new();
        for buf in data.iter_mut() {
            let mut h = Box::new(WAVEHDR { lpData: windows::core::PSTR(buf.as_mut_ptr()), dwBufferLength: BUFFER_BYTES as u32, ..Default::default() });
            waveInPrepareHeader(dev, &mut *h, size_of::<WAVEHDR>() as u32);
            waveInAddBuffer(dev, &mut *h, size_of::<WAVEHDR>() as u32);
            hdrs.push(h);
        }
        waveInStart(dev);
        let _ = opened.send(Ok(()));

        let mut written: u64 = 0;
        let mut failed = false;
        let mut drain = |hdrs: &mut Vec<Box<WAVEHDR>>, requeue: bool| {
            for h in hdrs.iter_mut() {
                if h.dwFlags & WHDR_DONE == 0 {
                    continue;
                }
                let n = h.dwBytesRecorded as usize;
                if n > 0 && !PAUSED.load(SeqCst) {
                    let bytes = std::slice::from_raw_parts(h.lpData.0 as *const u8, n);
                    if file.write_all(bytes).is_err() {
                        failed = true;
                        continue;
                    }
                    written += n as u64;
                    WRITTEN.store(written, SeqCst);
                    if written % HEADER_EVERY < n as u64 {
                        let _ = file.seek(SeekFrom::Start(0)).and_then(|_| file.write_all(&wav_header(written as u32))).and_then(|_| file.seek(SeekFrom::End(0)));
                    }
                    if let Ok(mut l) = LEVELS.lock() {
                        l.push_back(level(bytes));
                        while l.len() > LEVELS_KEPT {
                            l.pop_front();
                        }
                    }
                }
                if requeue {
                    h.dwFlags &= !WHDR_DONE;
                    waveInAddBuffer(dev, &mut **h, size_of::<WAVEHDR>() as u32);
                } else {
                    h.dwFlags &= !WHDR_DONE;
                }
            }
            !failed && written < MAX_SECONDS * BYTES_PER_SECOND
        };
        while !STOP.load(SeqCst) {
            WaitForSingleObject(event, 200);
            // A full disk or the time limit ends the memo and keeps what is there.
            if !drain(&mut hdrs, true) {
                break;
            }
        }
        waveInStop(dev);
        waveInReset(dev);
        drain(&mut hdrs, false);
        for h in hdrs.iter_mut() {
            waveInUnprepareHeader(dev, &mut **h, size_of::<WAVEHDR>() as u32);
        }
        let _ = waveInClose(dev);
        let _ = CloseHandle(event);
        let _ = file.seek(SeekFrom::Start(0));
        let _ = file.write_all(&wav_header(written as u32));
        crate::trace!("voice saved {} bytes", written);
    }
}

/// Starts a memo. Err carries a sentence for the user.
pub fn start() -> Result<PathBuf, String> {
    let mut state = STATE.lock().map_err(|_| "Recorder is busy.".to_string())?;
    if state.is_some() {
        return Err("Already recording.".into());
    }
    STOP.store(false, SeqCst);
    WRITTEN.store(0, SeqCst);
    set_paused(false);
    let path = new_path();
    let (tx, rx) = std::sync::mpsc::channel();
    let p = path.clone();
    let worker = std::thread::spawn(move || record(&p, &tx));
    match rx.recv_timeout(std::time::Duration::from_secs(3)) {
        Ok(Ok(())) => {
            crate::trace!("voice start {}", path.display());
            *state = Some(Recording { path: path.clone(), worker });
            Ok(path)
        }
        Ok(Err(e)) => {
            let _ = worker.join();
            Err(e)
        }
        Err(_) => {
            STOP.store(true, SeqCst);
            // The device may still open later, so clear away whatever it writes.
            std::thread::spawn(move || {
                let _ = worker.join();
                let _ = std::fs::remove_file(path);
            });
            Err("The microphone did not answer.".into())
        }
    }
}

/// Stops the memo and returns its file once it is written.
pub fn stop() -> Option<PathBuf> {
    let rec = STATE.lock().ok()?.take()?;
    STOP.store(true, SeqCst);
    let _ = rec.worker.join();
    Some(rec.path)
}

/// Stops the memo and deletes its file.
pub fn discard() {
    if let Some(p) = stop() {
        let _ = std::fs::remove_file(p);
        crate::trace!("voice discarded");
    }
}

struct Memo {
    path: PathBuf,
    modified: SystemTime,
    len: u64,
}

fn memos() -> Vec<Memo> {
    let Ok(rd) = std::fs::read_dir(folder()) else { return Vec::new() };
    let mut out: Vec<Memo> = rd
        .flatten()
        .filter_map(|e| {
            let md = e.metadata().ok()?;
            let p = e.path();
            if !(md.is_file() && p.extension().is_some_and(|x| x.eq_ignore_ascii_case("wav"))) {
                return None;
            }
            Some(Memo { path: p, modified: md.modified().ok()?, len: md.len() })
        })
        .collect();
    out.sort_by(|a, b| b.modified.cmp(&a.modified));
    out.truncate(SHOWN);
    out
}

pub fn content() -> Content {
    let recording = elapsed_ms().map(|ms| ms / 1000);
    let mut rows = vec![match recording {
        Some(secs) => Row {
            icon: IconSpec::Glyph(icons::STOP),
            title: "Stop and save".into(),
            sub: format!("Recording, {}:{:02}", secs / 60, secs % 60),
            right: String::new(),
            removable: false,
        },
        None => Row {
            icon: IconSpec::Glyph(icons::MIC),
            title: "Start recording".into(),
            sub: "Records the default microphone".into(),
            right: String::new(),
            removable: false,
        },
    }];
    let list = memos();
    for m in &list {
        rows.push(Row {
            icon: IconSpec::file(&m.path.to_string_lossy(), false),
            title: m.path.file_stem().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            sub: format!("{}  {}", seconds(m.len), crate::downloads::ago(m.modified)),
            right: String::new(),
            removable: false,
        });
    }
    rows.push(Row { icon: IconSpec::Glyph(icons::FOLDER), title: "Open recordings folder".into(), sub: folder().to_string_lossy().into_owned(), right: String::new(), removable: false });
    Content {
        title: "Voice memo".into(),
        meta: if recording.is_some() { "Recording".into() } else { format!("{} saved", list.len()) },
        rows,
        footer: "Click a memo to play it. Recording continues after the wheel closes.".into(),
        ..Default::default()
    }
}

/// What a click on row `idx` should do.
pub enum Click {
    Toggle,
    Play(PathBuf),
    Folder,
}

pub fn click(idx: usize) -> Option<Click> {
    if idx == 0 {
        return Some(Click::Toggle);
    }
    let list = memos();
    match list.get(idx - 1) {
        Some(m) => Some(Click::Play(m.path.clone())),
        None if idx == list.len() + 1 => Some(Click::Folder),
        None => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn header_matches_the_data_length() {
        let h = wav_header(32_000);
        assert_eq!(&h[0..4], b"RIFF");
        assert_eq!(u32::from_le_bytes(h[4..8].try_into().unwrap()), 32_036);
        assert_eq!(u32::from_le_bytes(h[40..44].try_into().unwrap()), 32_000);
        assert_eq!(seconds(44 + 32_000 * 3), "0:03");
    }

    #[test]
    fn louder_sound_gives_a_higher_level() {
        let tone = |a: i16| a.to_le_bytes().repeat(100);
        assert_eq!(level(&tone(0)), 0.0);
        assert!(level(&tone(300)) > 0.1 && level(&tone(300)) < level(&tone(5000)) && level(&tone(32000)) <= 1.0);
    }

    #[test]
    #[ignore = "needs a microphone"]
    fn records_a_short_file() {
        let path = start().expect("start");
        std::thread::sleep(std::time::Duration::from_millis(1500));
        let saved = stop().expect("stop");
        assert_eq!(saved, path);
        let len = std::fs::metadata(&path).unwrap().len();
        let _ = std::fs::remove_file(&path);
        assert!(len > 44 + 16_000, "only {len} bytes");
    }
}
