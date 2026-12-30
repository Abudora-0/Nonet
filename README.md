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
  <a href="https://nonet-wheel.vercel.app">Website</a> ·
  <a href="https://nonet-wheel.vercel.app/download">Download</a> ·
  <a href="https://nonet-wheel.vercel.app/docs">Docs</a> ·
  <a href="#how-it-works">How it works</a> ·
  <a href="#measured">Numbers</a>
</p>

<p align="center">
  <img alt="License: PolyForm Noncommercial" src="https://img.shields.io/badge/license-PolyForm%20Noncommercial-5B3FC4">
  <img alt="Platform: Windows 11 and 10" src="https://img.shields.io/badge/platform-Windows%2011%20%7C%2010-5B3FC4">
  <img alt="Written in Rust" src="https://img.shields.io/badge/written%20in-Rust-5B3FC4">
  <img alt="Installed size under 10 MB" src="https://img.shields.io/badge/installed-under%2010%20MB-5B3FC4">
  <img alt="Goes online only for the icon library" src="https://img.shields.io/badge/network-icon%20library%20only-5B3FC4">
</p>

<p align="center">
  <b>English</b> |
  <a href="docs/i18n/README.ur.md">اردو</a> |
  <a href="docs/i18n/README.hi.md">हिन्दी</a> |
  <a href="docs/i18n/README.es.md">Español</a> |
  <a href="docs/i18n/README.zh-CN.md">简体中文</a> |
  <a href="docs/i18n/README.ar.md">العربية</a> |
  <a href="docs/i18n/README.fr.md">Français</a> |
  <a href="docs/i18n/README.pt-BR.md">Português</a>
</p>

Nonet is a small Windows utility with three ways to open things. Hold the middle mouse button and a wheel appears under the pointer. Tap 0 on the numpad and type a short code to open an app, a folder, a file or a website. Or press numpad / to search every file on the PC.

It is meant to feel like part of Windows and to run well on a budget laptop. The agent that does the work uses about 6 MB of memory while idle and no measurable CPU.

The [website](https://nonet-wheel.vercel.app) has a working demo of the wheel and the numpad.

<p align="center">
  <img src="assets/screens/wheel-light.png" alt="The Nonet wheel in light mode" width="320">
  <img src="assets/screens/wheel-dark.png" alt="The Nonet wheel in dark mode" width="320">
</p>

## How it works

<p align="center">
  <img src="assets/how-it-works.svg" alt="Holding the middle mouse button opens a wheel of eight tools. Tapping 0 on the numpad and typing a short code runs a shortcut.">
</p>

### The wheel

Hold the middle mouse button for 200 ms and the wheel opens. Move toward a slice and release to pick it. Release in the middle to cancel. A quick middle click still reaches the app under the pointer.

If you have no middle button, press Alt + ` to open the same wheel and click a slice. The hotkey can be changed in settings. On a precision touchpad, a three-finger tap opens the wheel too. Windows runs its own action on that tap (Search by default), so set Three-finger tap to Nothing under Touchpad, Advanced gestures.

A page of the wheel holds eight slices, clockwise from the top, and there are two pages. Scroll over the wheel or click its centre to turn the page. Which features sit on it, and in what order, is your choice on the Features page of the settings. Sixteen are available:

| Feature | What it does |
| --- | --- |
| Search | Searches files and lists recent files before you type. Enter opens a result, Ctrl+Enter shows it in its folder, or goes inside it when it is a folder. |
| Switch | Lists open windows and brings the one you pick to the front. |
| Clipboard | Keeps the last 25 copies (text, images and files) in memory. Clicking one pastes it into the window you came from. In a File Explorer window that means real files: copied files are copied there, and a copied picture becomes a PNG. Pick several to paste them in one go. |
| Screenshot | Starts Windows screen clipping. |
| Apps | Opens the apps you pinned. The picker lists every installed app, so you never hunt for an exe. |
| Media | Play, pause, next, previous, volume and microphone mute. |
| Shelf | A temporary holding spot for files. You can open the wheel in the middle of a drag and drop onto it, then drag one or several files out later. |
| Quick note | Appends one line with a time stamp to a text file. |
| Downloads | The 60 latest files that arrived in the last 30 days, of any size and wherever they were saved. Click one to open it, or drag one or several out into any folder. |
| Folders | Your pinned folders, one click away. |
| Voice memo | Records the microphone to a WAV file in `%APPDATA%\Nonet\recordings`. A small card shows the time and a live level while it records, with buttons to pause, discard and save. Drag the card anywhere and it remembers the place. Past memos are listed in the panel, one click plays them. |
| Create | Makes a new folder or file right in the Explorer window you are working in, or on the Desktop, without opening another window. Type a name first, or leave it empty and rename it on the spot. Typing a whole file name such as `main.py` makes exactly that file. The Create page of the settings has ready-made templates (Word, Excel, Python, a web page and more), and any file of yours can be one.
| Usage | Processor, memory and disk space, and the five programs that use the most memory, updated every second while it is open. |
| Stats | Screen time today and the apps you used most, the network and its speed, data used, battery, and time since the last start. |
| Passwords | The few passwords you type all the time. Enter copies one and clears it from the clipboard after 30 seconds, Ctrl+Enter pastes it for you. |
| Customize | Colors or your own picture for the folders and shortcuts selected in Explorer, with the original one click away. From there you can also jump to the icon library for the selected folder. The Icons page of the settings does the same for apps pinned to the taskbar and on the Desktop, and searches about 10,000 free icons for the one you picked. A library icon can replace a folder or sit on its front. |

Typing a numpad code while the wheel is open runs it when you release the button or press Enter, depending on a setting.

In Clipboard, Downloads and Shelf, pick several rows with Ctrl+click, a click on the icon, Shift+click for a range, or Space. Ctrl+A picks all of them and Ctrl+C copies them.

### Numpad codes

Tap 0, then type one to three digits from 1 to 9. That gives 819 possible codes. A pop-up narrows to the matching shortcuts as you type. The code runs when you pause, press Enter, or type the third digit. You can also hold 0, type, and release it. A lone 0 still types a 0 after a short wait, and a number such as 1005 types normally. The settings let you pick tap only, hold only, or both, and set the pause. A fourth mode, No 0, skips the 0 entirely: you type the code on the numpad and Nonet only holds back digits that start one of your codes, so ordinary numbers still pass through.

### Search

Press numpad / anywhere and a search box opens, separate from the wheel. It looks through every drive, skips system folders such as Windows and Program Files, and includes AppData. Type the name of a folder and press Ctrl+Enter to search only inside it, and Backspace on an empty box to step back out. The results come from a small file index that Nonet builds in the background when Search opens and frees a few minutes after it closes. If [Everything](https://www.voidtools.com/) is running, Nonet uses it instead. The folders to search and to skip are set on the Search page.

## Settings

Notes and voice memos go to `%APPDATA%\Nonet` unless you pick other folders under Where things are saved on the Features page. The settings window follows Windows light and dark mode, or you can pick one of twelve themes and an optional Liquid glass look. A separate Windows style setting dresses the wheel, the pop-ups and this window as Windows 11, 8 and 10, 7, XP or 95. The older styles keep the finish of Windows 11 and swap in that era's colors and icons. The icons are read from your own copy of Windows, so Nonet ships none of them, and where Windows no longer has an XP icon the Windows 7 one is used. Shortcuts are managed on the Numpad page of the settings window, or by editing `%APPDATA%\Nonet\config.toml`.

<p align="center">
  <img src="assets/screens/settings-numpad.png" alt="The Numpad page of the settings window" width="640">
  <img src="assets/screens/settings-features.png" alt="The Features page of the settings window" width="640">
</p>

## Install

[Download `Nonet-0.1.6-setup.exe`](https://nonet-wheel.vercel.app/download) and run it. The installer is not code signed yet, so Windows SmartScreen may ask you to choose More info, then Run anyway.

To build it yourself you need Rust (stable, MSVC toolchain) on Windows:

```powershell
cargo build --release
cargo build --release -p nonet-setup
.\target\release\nonet-setup.exe
```

The second build packs the other two programs into the installer, so run the builds in that order. The installer works per user. It copies Nonet to `%LOCALAPPDATA%\Programs\Nonet`, adds a Start menu shortcut and a Settings entry under Apps, and starts Nonet with Windows. It never asks for administrator rights. `nonet-setup.exe --silent` skips the dialogs.

The Start menu shortcut has the hotkey Ctrl+Alt+N. If you quit Nonet from the tray, that hotkey starts it again, and while it runs it opens the settings. The settings window opens maximized.

To remove it, use Settings, Apps, Installed apps. Your settings in `%APPDATA%\Nonet` stay.

## Measured

Numbers from the release build on a Windows 11 development PC:

| | Target | Measured |
| --- | --- | --- |
| Idle memory (private) | under 15 MB | 6 MB (1.2 MB working set) |
| Idle CPU | about 0% | 0% over 20 s |
| Wheel visible after trigger | under 100 ms | 20 to 70 ms |
| Installed size | under 10 MB | 9.5 MB |

Low-end hardware has not been measured yet. `tools/measure.ps1` repeats these checks.

## Privacy and limits

- The always-on program makes no network calls, and nothing needs admin rights.
- The settings window goes online for one thing, the icon library on the Icons page. It downloads three icon lists and the pictures it shows from cdn.jsdelivr.net. Searches are matched on your PC, but that site can see which pictures were fetched.
- The library draws from [Dashboard Icons](https://github.com/homarr-labs/dashboard-icons) (Apache 2.0), [Simple Icons](https://simpleicons.org/) (CC0) and [Lucide](https://lucide.dev/) (ISC). App logos belong to their owners.
- Recent downloads are found by scanning your user folders and the top levels of your drives for a few seconds in the background when the panel opens, and only while it is open. Outside the Downloads folder, a file counts when it carries Windows' downloaded-from-the-internet mark, or when it is a video, archive, disk image or installer of 20 MB or more.
- Passwords are encrypted with your Windows account in `%APPDATA%\Nonet\passwords.bin`, are never drawn on screen by the wheel, and stay out of the clipboard histories of Nonet and Windows. Any program you run under your account could still decrypt them, so keep important ones in a full password manager.
- Screen time is one line per app per day in `%APPDATA%\Nonet\screen-time.toml`, kept for 30 days, and only counted while Stats is on the wheel.
- Changing the icon of a taskbar pin or shortcut edits that shortcut. Nonet keeps the original icon so it can be put back.
- A voice memo records only after you start it, and stops when you stop it, quit Nonet, or an hour passes. Windows shows its own microphone indicator while it records.
- Clipboard history stays in memory and is lost when Nonet exits. Content that password managers mark as private is skipped.
- The shelf stores references to files, never copies. Settings, notes and the shelf live in `%APPDATA%\Nonet`.
- The triggers may not work while a window running as administrator has focus.
- Nonet turns itself off in full-screen apps and games.
- Search keeps a file index in memory while it is open, roughly tens of MB on a large disk, and frees it a few minutes after you close it. Turn the index off on the Search page to fall back to recent files.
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

The Appearance page has five Windows styles, twelve themes and a Liquid glass option. Glass blurs the screen behind the wheel once when it opens, so nothing runs while it is idle. Design tokens live in `crates/core/src/theme.rs`. The logo source is `assets/nonet.svg`, and `node tools/make-icons.mjs` regenerates the icons.

The end-to-end scripts in `tools` drive the real hooks with injected input and need an unlocked desktop, for example `powershell -STA -File tools\test-wheel.ps1`.

## Contributing

Bug reports, ideas and pull requests are welcome. [CONTRIBUTING.md](CONTRIBUTING.md) explains how to send one, and the [code of conduct](CODE_OF_CONDUCT.md) applies to everyone taking part. Please report security problems the way [SECURITY.md](SECURITY.md) describes.

## License

[PolyForm Noncommercial License 1.0.0](LICENSE). You can use, change and share it for free for noncommercial purposes. Selling it or using it commercially is not allowed. The settings window uses [Slint](https://slint.dev) under its royalty-free license.
