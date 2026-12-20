# Asmo: project notes for Claude

Asmo is an original dynamic-notch app for Windows 10 and 11. It began as an
"inspired by" take on a Microsoft Store app called Notch Hub (by Neuron Software).
**Asmo has its own name, icon and look. Never copy Notch Hub's branding, artwork or
text, or any other product's** (for example, no Apple "Liquid Glass" and no copied
Rainmeter skins). Every design here is Asmo's own: a black island with a coral
accent (#ff7a59) and a side rail of tabs.

The owner is not a programmer. Explain in plain words, give step-by-step
instructions for Windows, and say clearly what has and hasn't been tested.

## Repository layout
- `native/`: **the current app, Asmo 2.x**, in Rust (Win32, Direct2D/DirectWrite, WinRT).
  One small `Asmo.exe` (about 1 MB) with no browser engine and no runtime to install.
- Root folder (`src/`, `package.json`): **Asmo 1.1**, the older Electron version
  (about 110 MB). It's kept for reference and isn't developed any more.
- `assets/icon.png`: Asmo's icon (original design). `native/res/` holds the .ico,
  the manifest, the version resource and `icon512.png` (the phone app icon).

## Building the native app (on Linux, cross-compiling for Windows)
```
rustup target add x86_64-pc-windows-gnu
sudo apt-get install -y gcc-mingw-w64-x86-64      # linker + windres
cd native && cargo build --release
# -> native/target/x86_64-pc-windows-gnu/release/Asmo.exe
```
`native/.cargo/config.toml` already selects the Windows target and the mingw linker.
To release: bump the version in `native/Cargo.toml`, `native/res/asmo.rc` (two places),
`native/res/asmo.manifest`, and the "Asmo 2.x (native)" text in `native/src/ui.rs`
(Settings tab). Then copy the exe into `native/dist/`, update `native/dist/README.txt`
(user-facing install notes), zip `Asmo.exe` + `README.txt` as
`native/dist/Asmo-<version>-win.zip`, and update the table in the root `README.md`.
`target/` and `dist/` are git-ignored. GitHub Releases can't be created from a cloud
session (HTTP 403), so the owner uploads zips to Releases by hand.

**Windows programs can't be run here.** Wine crashed in this container before starting
anything. Only pure-Rust parts can be tested on Linux: copy them into a small Linux
crate with stubs (this was done for `phone.rs`, and the ISO-week maths in `data.rs`),
and test the phone page with Playwright in iPhone emulation.

## Native modules (`native/src/`)
| File | What it does |
|---|---|
| `main.rs` | App state, the notch window (layered, `UpdateLayeredWindow`), animation, input, tray icon, timers, settings (`%APPDATA%\Asmo\native-settings.json`), all the glue |
| `ui.rs` | Drawing every notch tab, line icons (`icon_g`), weather icons, theme colours (solid or glass) |
| `gfx.rs` | Direct2D DC render target into a DIB; shapes, gradients, text, images |
| `media.rs` | Now playing through WinRT media sessions on a background thread |
| `net.rs` | WinHTTP GET; Open-Meteo weather; lrclib.net lyrics (fetched at run time, never stored in the repo) |
| `sys.rs` | Volume (Core Audio), full-screen check, shell actions, start with Windows, dark mode, text prompt window, blur (`SetWindowCompositionAttribute`) and window shapes |
| `data.rs` | Saved data (`native-data.json`): reminders, clipboard, shelf, dock pins; date and ISO-week helpers |
| `clip.rs` | Clipboard history through `AddClipboardFormatListener` |
| `dnd.rs` | OLE drop target (notch and dock) and dragging files out |
| `phone.rs` | Phone server on port 47821 (token in the link, kept in settings): Asmo Remote web app (Remote, Slides, Files tabs; installable to a Home Screen), streaming multipart uploads, remote commands |
| `dock.rs` | Taskbar-replacement dock: WinEvent hooks, app bar (keeps maximized windows above it), DWM live previews, folder stacks, pins, taskbar auto-hide that's restored on quit |
| `widgets.rs` | Six desktop widgets (owned by Progman, kept at the bottom of the window stack), Card, Glass or Minimal style |
| `library.rs` + `wallpaper.rs` | Live wallpaper: a library in `Videos\Asmo Wallpapers`, Media Foundation Media Engine (GPU decode) placed behind the icons via WorkerW, two animated wallpapers (Aurora, Drift), auto-pause |
| `notif.rs` | Windows notifications through `UserNotificationListener`, checked every 1.5 s (no events for unpackaged apps) |

## Version history
1.0 and 1.1 were Electron. 2.0 was the native notch, 2.1 added calendar, clipboard, shelf and phone
transfer, 2.2 the dock, 2.3 the glass look, 2.4 desktop widgets, 2.5 live wallpaper,
2.6 Windows notifications, and **2.7 (current)** the phone remote.

## Status: important
- **No native version (2.0 to 2.7) has ever been run on Windows.** They compile cleanly,
  and the code was reviewed by hand. The first priority is the owner's real-PC test
  results; fix whatever they report.
- Riskiest parts: the dock (taskbar auto-hide, app bar), blur on layered windows
  (glass), the WorkerW live-wallpaper trick (24H2 vs older layouts), notification
  access for an unpackaged exe, and widgets staying on the desktop through Win+D.
- The owner's goal is roughly 13 MB of memory and under 1% CPU at idle. It hasn't been
  measured yet. The Settings tab shows Asmo's memory use.

## Ideas not done yet
- Installer and automatic updates from GitHub Releases
- Multi-monitor support (everything is on the primary screen today)
- Meeting join cards (Outlook or Google calendar), AI coding-tool status, custom cursors, more languages
- Animated GIF wallpapers (they show as still pictures today)
- A native iPhone companion (SwiftUI app with WidgetKit and a Live Activity). It needs a
  Mac with Xcode and an Apple Developer account. Ask the owner whether they have a Mac
  before starting. Asmo Remote (the phone web app) is the iPhone part for now.

## Git
Work on `main` in this repository and push after each finished change.
