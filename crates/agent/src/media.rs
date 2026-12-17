//! Media: transport keys, volume and microphone mute. Keys go through the media key codes so every
//! player reacts the way it does to a keyboard. Microphone mute uses Core Audio.

use crate::icons;
use crate::panel::{Content, IconSpec, Row};
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::{eCapture, eConsole, eRender, EDataFlow, IMMDeviceEnumerator, MMDeviceEnumerator};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use windows::Win32::UI::Input::KeyboardAndMouse::*;

#[derive(Clone, Copy, PartialEq)]
pub enum Action {
    PlayPause,
    Next,
    Prev,
    VolUp,
    VolDown,
    Mute,
    Mic,
}

const ACTIONS: [Action; 7] = [Action::PlayPause, Action::Next, Action::Prev, Action::VolUp, Action::VolDown, Action::Mute, Action::Mic];

fn endpoint(flow: EDataFlow) -> Option<IAudioEndpointVolume> {
    unsafe {
        let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
        let dev = en.GetDefaultAudioEndpoint(flow, eConsole).ok()?;
        dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None).ok()
    }
}

fn volume() -> Option<(u32, bool)> {
    let ep = endpoint(eRender)?;
    unsafe { Some(((ep.GetMasterVolumeLevelScalar().ok()? * 100.0).round() as u32, ep.GetMute().ok()?.as_bool())) }
}

fn mic_muted() -> Option<bool> {
    let ep = endpoint(eCapture)?;
    unsafe { Some(ep.GetMute().ok()?.as_bool()) }
}

pub fn content() -> Content {
    let vol = volume();
    let mic = mic_muted();
    let row = |glyph: &'static [&'static str], title: &str, sub: String| Row {
        icon: IconSpec::Glyph(glyph),
        title: title.into(),
        sub,
        right: String::new(),
        removable: false,
    };
    let muted = vol.map(|v| v.1).unwrap_or(false);
    let rows = vec![
        row(icons::PLAY_PAUSE, "Play or pause", "Whatever is playing".into()),
        row(icons::NEXT, "Next track", "Skip forward".into()),
        row(icons::PREV, "Previous track", "Go back".into()),
        row(icons::VOL_UP, "Volume up", vol.map(|v| format!("Volume {}%", v.0)).unwrap_or_else(|| "Louder".into())),
        row(icons::VOL_DOWN, "Volume down", vol.map(|v| format!("Volume {}%", v.0)).unwrap_or_else(|| "Quieter".into())),
        row(icons::VOL_MUTE, if muted { "Unmute sound" } else { "Mute sound" }, if muted { "Sound is muted".into() } else { "Sound is on".into() }),
        row(
            if mic == Some(true) { icons::MIC_OFF } else { icons::MIC },
            if mic == Some(true) { "Unmute microphone" } else { "Mute microphone" },
            match mic {
                Some(true) => "Microphone is muted".into(),
                Some(false) => "Microphone is on".into(),
                None => "No microphone found".into(),
            },
        ),
    ];
    Content {
        title: "Media".into(),
        rows,
        footer: "Click or press Enter. The wheel stays open for repeated presses.".into(),
        ..Default::default()
    }
}

fn tap(vk: VIRTUAL_KEY) {
    let key = |up: bool| INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: vk,
                wScan: 0,
                dwFlags: if up { KEYEVENTF_KEYUP | KEYEVENTF_EXTENDEDKEY } else { KEYEVENTF_EXTENDEDKEY },
                time: 0,
                dwExtraInfo: crate::hooks::TAG,
            },
        },
    };
    unsafe {
        SendInput(&[key(false), key(true)], std::mem::size_of::<INPUT>() as i32);
    }
}

pub fn activate(idx: usize) {
    let Some(a) = ACTIONS.get(idx) else { return };
    match a {
        Action::PlayPause => tap(VK_MEDIA_PLAY_PAUSE),
        Action::Next => tap(VK_MEDIA_NEXT_TRACK),
        Action::Prev => tap(VK_MEDIA_PREV_TRACK),
        Action::VolUp => tap(VK_VOLUME_UP),
        Action::VolDown => tap(VK_VOLUME_DOWN),
        Action::Mute => tap(VK_VOLUME_MUTE),
        Action::Mic => {
            if let Some(ep) = endpoint(eCapture) {
                unsafe {
                    let now = ep.GetMute().map(|b| b.as_bool()).unwrap_or(false);
                    let _ = ep.SetMute(!now, std::ptr::null());
                }
            }
        }
    }
}
