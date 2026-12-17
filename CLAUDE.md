# Nonet

Nonet is a very lightweight Windows utility: a radial wheel plus global numpad launch codes.
It must feel like a built-in Windows feature and run well on budget PCs.

## Project rules
- No em dashes anywhere in project files (code, comments, docs, UI text, commit messages).
- AI must never appear as an author in commit history (no Co-Authored-By or similar).
- Build one milestone at a time and test it before moving on.
- Replies to the user are always in English.

## Tech and limits
- Rust, Windows 11 first, Windows 10 should also work.
- `crates/agent` (nonet.exe): always-on agent. Low-level hooks, clipboard listener, tray icon.
  Wheel and pop-ups are drawn natively with Direct2D, created on demand and destroyed after use.
- `crates/settings` (nonet-settings.exe): separate process, Slint with custom Fluent-like components.
- `crates/core`: config, code matching and theme tokens shared by both.
- `crates/setup`: tiny no-admin installer.
- Targets: idle RAM under 15 MB, idle CPU about 0%, wheel visible under 100 ms, installed size under 10 MB.
- No admin rights, no network calls, DPI aware. Data lives in %APPDATA%\Nonet.
- Off in full-screen apps and games.
- Accepted limit: triggers may not work while an admin window has focus.

## Design
- Native Windows 11 look, calm and professional. Follows Windows light/dark mode.
- Font: Segoe UI Variable. Light accent #5B3FC4, dark accent #B9A6FF.
- Tokens live in `crates/core/src/theme.rs`. Keep the agent and settings UI in sync with them.
- Logo source of truth: `assets/nonet.svg`. Generate icons with `node tools/make-icons.mjs`.

## Milestones
1. Agent, tray icon, numpad launcher reading shortcuts from a config file.
2. Numpad pop-up and the Numpad settings page.
3. Wheel with both triggers.
4. Search and Clipboard.
5. Shelf, Switch, Apps, Screenshot, Media, Quick note.
6. Remaining settings pages, installer, performance check against the targets.
