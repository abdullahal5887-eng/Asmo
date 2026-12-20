# Asmo: a dynamic notch for Windows 10 and 11

This repository has two versions of Asmo:

| | Asmo 2.7 (native) — `native/` | Asmo 1.1 (Electron) — root folder |
|---|---|---|
| Download size | about 500 KB | about 110 MB |
| Memory | aimed at 15–30 MB | about 150–300 MB |
| Built with | Rust, Direct2D, DirectWrite, WinRT | Electron (HTML/JS) |
| Features | Notch (clock, weather, music with synced lyrics, calendar and reminders, focus timer, clipboard history, file shelf, phone transfer, quick settings) and the dock (live window previews, folder stacks, pins, Recycle Bin, keeps maximized windows above it), with a solid or glass look, plus six desktop widgets (date & week, clock, weather, system meters, month calendar, now playing) live wallpaper with your own library, Windows notifications in the notch, and a phone remote (music, volume, slides, files) you can add to an iPhone or Android Home Screen | The same notch and dock, with still-image previews |

The native version now has everything the Electron version has.

## Asmo 2.7 (native)
Download `Asmo-2.7.0-win.zip`, put **Asmo.exe** in a folder you'll keep, and double-click it. There's no installer and nothing else to install. Settings shows how much memory Asmo is using.

Build it from Linux or Windows with Rust:
```
cd native
rustup target add x86_64-pc-windows-gnu   # on Linux, also install mingw-w64
cargo build --release
```

## Asmo 1.1 (Electron)

## Install
1. Download `Asmo-1.1.0-win.zip`.
2. Right-click it, choose **Extract All…**, and pick a folder you'll keep, such as `C:\Asmo`.
3. Open that folder and double-click **Asmo.exe**.
   - If Windows shows "Windows protected your PC", click **More info**, then **Run anyway**. This appears because the app isn't code-signed.
   - The first time you scan the phone QR code, Windows Firewall may ask about Asmo. Allow it on **Private networks**.
4. To start Asmo with Windows, open **Settings** (gear icon) and tick **Start with Windows**, or use the tray icon menu.

## Use
- Hover over the black pill at the top of the screen to open it. Move the mouse away to close it.
- Drag files onto the pill to drop them on the Shelf.
- Tray icon (near the clock): left-click to hide or show Asmo, right-click for the menu and Quit.

## Features
| Tab | What it does |
|---|---|
| Home | Clock, date, web search, weather, now playing, upcoming reminders |
| Music | Album art, play/pause/next/previous, seek bar, synced lyrics from lrclib.net. Works with Spotify, browsers and any app that shows up in Windows' media controls |
| Calendar | Month view, reminders with a time, and a Windows notification when one is due |
| Timer | Focus/break timer (25/50/5/15 or custom). The countdown shows in the pill |
| Clipboard | Last 40 copied texts. Click one to copy it again |
| Shelf + Phone | Keep files handy and drag them out to any app. Scan the QR code to send files and text between your phone and PC over Wi-Fi. Received files go to `Downloads\Asmo` |
| Quick settings | Volume slider and mute, Wi-Fi, Bluetooth, dark mode, night light, do not disturb, screenshot, display, sound, Task Manager, calculator, files, lock PC |
| Settings | Weather city, 24-hour clock, lyrics on/off, hide in full screen, phone transfer on/off, start with Windows, accent colour |

Asmo hides on its own when a full-screen game or video is open.

## Dock
A dock along the bottom of the screen that takes the place of the Windows taskbar.

- **Start button** on the left opens the Start menu. Right-click it for Show desktop, Task Manager and Settings.
- **Pinned apps.** Click one to open it. If it's already open, the click switches to it, and clicking again minimizes it. Middle-click opens a new window.
- **Open apps** show a dot underneath. The app you're using has a coral bar.
- **Live previews.** Hover over an open app to see its windows. Click a preview to switch to it, or ✕ to close it.
- **Folder stacks.** Pinned folders (Downloads and Documents by default) open a grid of their newest files.
- **Recycle Bin** on the right. Right-click it to empty it.
- **Pin things** by dragging an app, shortcut, file or folder onto the dock, or right-click an open app and choose **Pin to dock**.
- **Reorder** pins by dragging them, or right-click and choose Move left / Move right. Right-click and choose **Unpin** to remove one.
- **Settings tab:** turn the dock on or off, hide the Windows taskbar, change the icon size, and turn icon magnify on or off.

While the dock is on, the Windows taskbar is set to auto-hide. Touch the very bottom edge of the screen to bring it up for the system tray icons. Asmo puts the taskbar back the way it was when it quits. If it ever stays hidden, turn "Hide the Windows taskbar" off in Asmo's settings, or right-click the taskbar and choose **Taskbar settings → Automatically hide the taskbar** off.

## Build from source
Needs Node.js 18 or newer.
```
npm install
npm start          # run it
npm run dist       # build dist\Asmo-Setup-1.1.0.exe and the zip (run this on Windows)
```
