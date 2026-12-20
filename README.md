# Asmo: a dynamic notch for Windows 10 and 11

## Install
1. Download `Asmo-1.0.0-win.zip`.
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

## Build from source
Needs Node.js 18 or newer.
```
npm install
npm start          # run it
npm run dist       # build dist\Asmo-Setup-1.0.0.exe and the zip (run this on Windows)
```
