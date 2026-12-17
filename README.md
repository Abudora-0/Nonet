<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/nonet-wordmark-dark.svg">
    <img src="assets/nonet-wordmark-light.svg" alt="Nonet" width="320">
  </picture>
</p>

<p align="center">
  A radial wheel and numpad launch codes for Windows.
</p>

<p align="center">
  <a href="https://nonet-psi.vercel.app">Website</a> ·
  <a href="#install">Install</a> ·
  <a href="#how-it-works">How it works</a> ·
  <a href="#measured">Numbers</a>
</p>

<p align="center">
  <img alt="License: MIT" src="https://img.shields.io/badge/license-MIT-5B3FC4">
  <img alt="Platform: Windows 11 and 10" src="https://img.shields.io/badge/platform-Windows%2011%20%7C%2010-5B3FC4">
  <img alt="Written in Rust" src="https://img.shields.io/badge/written%20in-Rust-5B3FC4">
  <img alt="Installed size under 10 MB" src="https://img.shields.io/badge/installed-9%20MB-5B3FC4">
  <img alt="No network calls" src="https://img.shields.io/badge/network-none-5B3FC4">
</p>

Nonet is a small Windows utility with two ways to open things. Hold the middle mouse button and a wheel appears under the pointer. Or tap 0 on the numpad and type a short code. The code opens an app, a folder, a file or a website.

It is meant to feel like part of Windows and to run well on a budget laptop. The agent that does the work uses about 6 MB of memory while idle and no measurable CPU.

The landing page, with a working demo of the wheel and the numpad, is at [nonet-psi.vercel.app](https://nonet-psi.vercel.app).

<p align="center">
  <img src="assets/screens/wheel-light.png" alt="The Nonet wheel in light mode" width="320">
  <img src="assets/screens/wheel-dark.png" alt="The Nonet wheel in dark mode" width="320">
</p>

## How it works

### The wheel

Hold the middle mouse button for 200 ms and the wheel opens. Move toward a slice and release to pick it. Release in the middle to cancel. A quick middle click still reaches the app under the pointer.

If you have no middle button, press Alt + ` to open the same wheel and click a slice. The hotkey can be changed in settings. On a precision touchpad, a three-finger tap opens the wheel too. Windows runs its own action on that tap (Search by default), so set Three-finger tap to Nothing under Touchpad, Advanced gestures.

The eight slices run clockwise from the top:

| Slice | What it does |
| --- | --- |
| Search | Searches files through [Everything](https://www.voidtools.com/) and lists recent files before you type. Enter opens a result, Ctrl+Enter shows it in its folder. |
| Switch | Lists open windows and brings the one you pick to the front. |
| Clipboard | Keeps the last 25 copies (text, images and files) in memory. Clicking one pastes it into the window you came from. |
| Screenshot | Starts Windows screen clipping. |
| Apps | Opens the apps you pinned. |
| Media | Play, pause, next, previous, volume and microphone mute. |
| Shelf | A temporary holding spot for files. You can open the wheel in the middle of a drag and drop onto it. |
| Quick note | Appends one line with a time stamp to a text file. |

Typing a numpad code while the wheel is open runs it when you release the button or press Enter, depending on a setting.

### Numpad codes

Tap 0, then type one to three digits from 1 to 9. That gives 819 possible codes. A pop-up narrows to the matching shortcuts as you type. The code runs when you pause, press Enter, or type the third digit. You can also hold 0, type, and release it. A lone 0 still types a 0 after a short wait, and a number such as 1005 types normally. The settings let you pick tap only, hold only, or both, and set the pause.

Shortcuts are managed on the Numpad page of the settings window, or by editing `%APPDATA%\Nonet\config.toml`.

<p align="center">
  <img src="assets/screens/settings-numpad.png" alt="The Numpad page of the settings window" width="640">
</p>

## Install

Download `Nonet-0.1.1-setup.exe` from the [latest release](https://github.com/Abudora-0/Nonet/releases/latest) and run it. The installer is not code signed yet, so Windows SmartScreen may ask you to choose More info, then Run anyway.

To build it yourself you need Rust (stable, MSVC toolchain) on Windows:

```powershell
cargo build --release
cargo build --release -p nonet-setup
.\target\release\nonet-setup.exe
```

The second build packs the other two programs into the installer, so run the builds in that order. The installer works per user. It copies Nonet to `%LOCALAPPDATA%\Programs\Nonet`, adds a Start menu shortcut and a Settings entry under Apps, and starts Nonet with Windows. It never asks for administrator rights. `nonet-setup.exe --silent` skips the dialogs.

To remove it, use Settings, Apps, Installed apps. Your settings in `%APPDATA%\Nonet` stay.

## Measured

Numbers from the release build on a Windows 11 development PC:

| | Target | Measured |
| --- | --- | --- |
| Idle memory (private) | under 15 MB | 6 MB (1.2 MB working set) |
| Idle CPU | about 0% | 0% over 20 s |
| Wheel visible after trigger | under 100 ms | 20 to 70 ms |
| Installed size | under 10 MB | 9.0 MB |

Low-end hardware has not been measured yet. `tools/measure.ps1` repeats these checks.

## Privacy and limits

- Nonet makes no network calls and needs no admin rights.
- Clipboard history stays in memory and is lost when Nonet exits. Content that password managers mark as private is skipped.
- The shelf stores references to files, never copies. Settings, notes and the shelf live in `%APPDATA%\Nonet`.
- The triggers may not work while a window running as administrator has focus.
- Nonet turns itself off in full-screen apps and games.
- File search needs Everything to be running. Without it, search still shows and filters recent files.
- The Everything connection has been tested against a stand-in window that speaks its message protocol, not against a real Everything install.

## Project layout

| Path | Contents |
| --- | --- |
| `crates/agent` | `nonet.exe`: the always-on agent with the input hooks, clipboard listener, tray icon, and the wheel and panels drawn with Direct2D. |
| `crates/settings` | `nonet-settings.exe`: the settings window, a separate process built with Slint. |
| `crates/core` | Config, code matching and the design tokens that both programs share. |
| `crates/setup` | `nonet-setup.exe`: the per-user installer. |
| `site` | The landing page. |
| `tools` | End-to-end test scripts, the performance check and the icon generator. |

The Appearance page has eight themes and a Liquid glass option. Glass blurs the screen behind the wheel once when it opens, so nothing runs while it is idle. Design tokens live in `crates/core/src/theme.rs`. The logo source is `assets/nonet.svg`, and `node tools/make-icons.mjs` regenerates the icons.

The end-to-end scripts in `tools` drive the real hooks with injected input and need an unlocked desktop, for example `powershell -STA -File tools\test-wheel.ps1`.

## License

MIT, see [LICENSE](LICENSE). The settings window uses [Slint](https://slint.dev) under its royalty-free license.
