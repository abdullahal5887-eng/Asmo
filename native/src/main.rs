// Asmo (native): a dynamic notch for Windows 10 and 11, drawn with Direct2D into a layered window.
#![windows_subsystem = "windows"]
mod clip;
mod data;
mod dnd;
mod dock;
mod gfx;
mod media;
mod net;
mod notif;
mod phone;
mod sys;
mod library;
mod ui;
mod wallpaper;
mod widgets;

use gfx::{Gfx, R};
use media::{Cmd, Media};
use net::{Lyrics, Weather};
use serde::{Deserialize, Serialize};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const WIN_W: f32 = 760.0;
pub const WIN_H: f32 = 470.0;
pub const PANEL_W: f32 = 720.0;
pub const PANEL_H: f32 = 420.0;

const WM_APP_MEDIA: u32 = WM_APP + 1;
const WM_APP_REDRAW: u32 = WM_APP + 2;
const WM_APP_TRAY: u32 = WM_APP + 3;
const WM_MOUSELEAVE: u32 = 0x02A3;
const WM_CLIPBOARDUPDATE: u32 = 0x031D;
const WM_APP_DROP: u32 = WM_APP + 4;
const WM_APP_PHONE: u32 = WM_APP + 5;
const ID_WIDGETS: usize = 5;
const WM_APP_LIBRARY: u32 = WM_APP + 6;
const WM_APP_NOTIF: u32 = WM_APP + 7;
const ID_ANIM: usize = 1;
const ID_TICK: usize = 2;
const ID_CLOSE: usize = 3;
const ID_WEATHER: usize = 4;

pub const ACCENTS: [u32; 7] = [0xff7a59, 0x4ade80, 0x38bdf8, 0xa78bfa, 0xf472b6, 0xfacc15, 0xf5f5f5];

#[derive(Serialize, Deserialize, Clone)]
#[serde(default)]
pub struct Settings {
    pub city: String,
    pub lat: Option<f64>,
    pub lon: Option<f64>,
    pub use24h: bool,
    pub lyrics: bool,
    pub hide_fullscreen: bool,
    pub phone: bool,
    pub accent: usize,
    pub dock: bool,
    pub hide_taskbar: bool,
    pub dock_size: u32,
    pub dock_magnify: bool,
    pub dock_reserve: bool,
    /// the taskbar's own setting before Asmo hid it, so it can be put back
    pub tb_orig: Option<u32>,
    pub glass: bool,
    pub glass_tint: u8,
    pub widgets_on: Vec<bool>,
    pub widget_pos: Vec<Option<(f32, f32)>>,
    pub widget_style: u8,
    pub widget_size: u8,
    pub widget_lock: bool,
    pub widget_seconds: bool,
    /// live wallpaper: 0 none, 1 a video from the library, 2 one of Asmo's animated ones
    pub wall_kind: u8,
    pub wall_path: String,
    pub wall_fit: u8,
    pub wall_sound: bool,
    pub wall_pause_max: bool,
    pub wall_pause_battery: bool,
    /// the Windows wallpaper from before a picture was set here
    pub wall_prev: String,
    pub notif_on: bool,
    pub notif_popup: bool,
    pub notif_private: bool,
    /// the secret in the phone link; kept so a phone's saved Home Screen app keeps working
    pub phone_token: String,
}
impl Default for Settings {
    fn default() -> Self { Settings { city: String::new(), lat: None, lon: None, use24h: false, lyrics: true, hide_fullscreen: true, phone: true, accent: 0, dock: true, hide_taskbar: true, dock_size: 48, dock_magnify: true, dock_reserve: true, tb_orig: None, glass: false, glass_tint: 1,
        widgets_on: vec![true, true, false, true, false, false], widget_pos: vec![None; 6], widget_style: 0, widget_size: 1, widget_lock: false, widget_seconds: false,
        wall_kind: 0, wall_path: String::new(), wall_fit: 0, wall_sound: false, wall_pause_max: true, wall_pause_battery: true, wall_prev: String::new(),
        notif_on: true, notif_popup: true, notif_private: false, phone_token: String::new() } }
}
fn settings_path() -> std::path::PathBuf {
    let base = std::env::var("APPDATA").unwrap_or_else(|_| ".".into());
    std::path::Path::new(&base).join("Asmo").join("native-settings.json")
}
fn load_settings() -> Settings {
    std::fs::read_to_string(settings_path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab { Home, Music, Calendar, Timer, Clipboard, Shelf, Notifications, Controls, Widgets, Wallpaper, Settings }

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Act {
    Tab(Tab), Media(u8), Seek, Volume, Mute, Tile(usize), Search, City, Toggle(u8), Accent(usize),
    Preset(usize), TimerStart, TimerReset, TimerMinus, TimerPlus, TimerSet, Lyrics,
    CalPrev, CalNext, CalDay(u32, u32, u32), RemAdd, RemToggle(u64), RemDel(u64),
    ClipCopy(u64), ClipDel(u64), ClipClear, ClipList,
    ShelfOpen(u64), ShelfDel(u64), ShelfClear, ShelfReceived, ShelfList,
    DockToggle(u8), DockSize(u32), Look(bool), Tint(u8),
    WidgetOn(usize), WidgetStyle(u8), WidgetSize(u8), WidgetLock, WidgetSeconds, WidgetReset,
    WallGen(usize), WallLib(usize), WallDel(usize), WallAdd, WallFolder, WallStop, WallFit(u8), WallToggle(u8), WallList,
    NotifOpen(u32), NotifDel(u32), NotifClear, NotifList, NotifToggle(u8), NotifPrivacy, NotifRetry,
}

pub struct Timer { pub total: u32, pub left: u32, pub running: bool, pub end_at: Option<Instant>, pub mode: &'static str, pub sessions: u32, pub preset: usize, pub custom: u32 }

pub struct App {
    pub hwnd: HWND,
    pub g: Gfx,
    pub scale: f32,
    pub mon: RECT,
    pub s: Settings,
    pub media: Arc<Mutex<Media>>,
    pub media_tx: Sender<Cmd>,
    pub m: Media,                     // copy for this frame
    pub art: Option<ID2D1Bitmap>,
    pub art_gen: u32,
    pub weather: Arc<Mutex<Option<Weather>>>,
    pub lyrics: Arc<Mutex<(String, Lyrics)>>,
    pub lyr_key: String,
    pub lyr_offset: f32,
    pub lyr_manual_until: Option<Instant>,
    pub lyr_heights: (String, f32, Vec<f32>),  // cached line heights: (song, width, heights)
    pub tab: Tab,
    pub open_from: f32,
    pub open_to: f32,
    pub open_t: f32,
    pub anim_start: Instant,
    pub pill_w: f32,
    pub pill_h: f32,
    pub pill_from: (f32, f32),
    pub pill_target: (f32, f32),
    pub pill_anim_start: Instant,
    pub hits: Vec<(R, Act)>,
    pub hover: Option<Act>,
    pub mouse: (f32, f32),
    pub down: Option<Act>,
    pub tracking: bool,
    pub timer: Timer,
    pub vol: Option<(f32, bool)>,
    pub alert: Option<(String, Instant)>,
    pub hidden_user: bool,
    pub hidden_fs: bool,
    pub last_pill_text: String,
    pub view_x: f32,                  // left edge of the drawn area, in full-window DIPs
    pub autostart: bool,
    pub tray_msg: u32,
    pub mem_mb: f32,
    pub bars_t: f32,
    // stage 2
    pub d: data::Data,
    pub cal_month: (u32, u32),
    pub cal_sel: (u32, u32, u32),
    pub clip_scroll: f32,
    pub shelf_scroll: f32,
    pub icons: std::collections::HashMap<String, Option<ID2D1Bitmap>>,
    pub drops: Arc<Mutex<Vec<dnd::DropEvent>>>,
    pub phone: phone::Phone,
    pub qr: Option<(String, qrcodegen::QrCode)>,
    pub ignore_clip: u8,
    pub flash: Option<(u64, Instant)>,
    pub press: Option<(u64, f32, f32)>,
    pub dock: Option<Box<dock::Dock>>,
    pub island_now: (R, f32),
    pub shapes: Vec<sys::Shape>,
    pub widgets: Option<Box<widgets::Widgets>>,
    pub wall: Option<Box<wallpaper::Live>>,
    pub wall_pause: Option<&'static str>,
    pub lib: Vec<library::Entry>,
    pub lib_thumbs: library::Thumbs,
    pub lib_bmps: std::collections::HashMap<String, ID2D1Bitmap>,
    pub lib_scroll: f32,
    pub lib_import: Arc<Mutex<Option<usize>>>,
    pub lib_busy: bool,
    pub notifs: notif::Shared,
    pub notif_tx: Option<Sender<notif::Cmd>>,
    pub notif_icons: std::collections::HashMap<String, Option<ID2D1Bitmap>>,
    pub notif_scroll: f32,
    pub alert_icon: Option<String>,
}

static mut APP: Option<Box<App>> = None;
#[allow(static_mut_refs)]
fn app() -> Option<&'static mut App> { unsafe { APP.as_deref_mut() } }

fn ease(t: f32) -> f32 { let t = t.clamp(0.0, 1.0); 1.0 - (1.0 - t).powi(3) }

impl App {
    pub fn accent(&self) -> u32 { ACCENTS[self.s.accent.min(ACCENTS.len() - 1)] }
    pub fn is_open(&self) -> bool { self.open_t > 0.001 || self.open_to > 0.0 }
    fn animating(&self) -> bool { (self.open_t - self.open_to).abs() > 0.0005 || (self.pill_w - self.pill_target.0).abs() > 0.3 || (self.pill_h - self.pill_target.1).abs() > 0.3 }

    pub fn save(&self) {
        let p = settings_path();
        if let Some(d) = p.parent() { let _ = std::fs::create_dir_all(d); }
        if let Ok(j) = serde_json::to_string_pretty(&self.s) { let _ = std::fs::write(p, j); }
    }

    fn place(&mut self) {
        unsafe {
            let mon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
            let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
            let _ = GetMonitorInfoW(mon, &mut mi);
            self.mon = mi.rcMonitor;
            let (mut dx, mut dy) = (96u32, 96u32);
            let _ = GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
            self.scale = dx as f32 / 96.0;
        }
    }

    /// Draw and put the frame on screen. Collapsed, the window is only as big as the pill.
    pub fn render(&mut self) {
        if self.hidden_user || self.hidden_fs { return; }
        let open = self.is_open() || self.animating();
        let (w, h, vx) = if open { (WIN_W, WIN_H, 0.0) } else {
            let pw = self.pill_w.ceil() + 2.0;
            (pw, self.pill_h.ceil() + 1.0, ((WIN_W - pw) / 2.0).floor())
        };
        self.view_x = vx;
        unsafe {
            if self.g.resize(w, h, self.scale).is_err() { return; }
            self.g.begin();
            self.g.translate(-vx, 0.0);
            self.hits.clear();
            self.m = self.media.lock().map(|g| g.clone()).unwrap_or_default();
            self.draw();
            let _ = self.g.end();
            let full_x = self.mon.left + ((self.mon.right - self.mon.left) as f32 - WIN_W * self.scale) as i32 / 2;
            self.g.present(self.hwnd, full_x + (vx * self.scale).round() as i32, self.mon.top);
        }
        if self.s.glass {
            let (isl, rad) = self.island_now;
            let k = self.scale;
            let sh = vec![sys::Shape { l: ((isl.x - vx) * k).floor() as i32, t: 0, r: ((isl.right() - vx) * k).ceil() as i32, b: (isl.bottom() * k).ceil() as i32, rad: (rad * k).round() as i32, top_round: false }];
            if sh != self.shapes { sys::set_shapes(self.hwnd, &sh); self.shapes = sh; }
        }
    }

    fn start_anim(&mut self) { unsafe { SetTimer(self.hwnd, ID_ANIM, 15, None); } }

    pub fn open(&mut self) {
        unsafe { let _ = KillTimer(self.hwnd, ID_CLOSE); }
        if self.open_to < 1.0 {
            self.open_from = self.open_t; self.open_to = 1.0; self.anim_start = Instant::now();
            if self.tab == Tab::Controls { self.vol = sys::volume(); }
            if self.tab == Tab::Settings { self.mem_mb = mem_mb(); }
            self.start_anim();
        }
    }
    pub fn close(&mut self) {
        if self.open_to > 0.0 {
            self.open_from = self.open_t; self.open_to = 0.0; self.anim_start = Instant::now();
            self.down = None; self.hover = None;
            self.start_anim();
        }
    }

    /// The size the closed pill should have right now.
    pub fn pill_size_target(&mut self) -> (f32, f32) {
        if self.alert.is_some() { if self.alert_icon.is_some() { (430.0, 40.0) } else { (360.0, 40.0) } }
        else if self.timer.running || self.m.has() { (330.0, 34.0) }
        else { (200.0, 34.0) }
    }
    fn update_pill_target(&mut self) {
        self.m = self.media.lock().map(|g| g.clone()).unwrap_or_default();
        let t = self.pill_size_target();
        if t != self.pill_target {
            self.pill_from = (self.pill_w, self.pill_h); self.pill_target = t; self.pill_anim_start = Instant::now();
            self.start_anim();
        }
    }

    fn anim_step(&mut self) {
        let p = self.anim_start.elapsed().as_secs_f32() / 0.34;
        self.open_t = if p >= 1.0 { self.open_to } else { self.open_from + (self.open_to - self.open_from) * ease(p) };
        let q = self.pill_anim_start.elapsed().as_secs_f32() / 0.38;
        if q >= 1.0 { self.pill_w = self.pill_target.0; self.pill_h = self.pill_target.1; }
        else { self.pill_w = self.pill_from.0 + (self.pill_target.0 - self.pill_from.0) * ease(q); self.pill_h = self.pill_from.1 + (self.pill_target.1 - self.pill_from.1) * ease(q); }
        self.bars_t += 0.016;
        self.render();
        unsafe {
            if !self.animating() {
                let _ = KillTimer(self.hwnd, ID_ANIM);
                // the little music bars in the closed pill: a slow, cheap animation on a tiny bitmap
                if !self.is_open() && self.m.playing && self.alert.is_none() && !self.timer.running { SetTimer(self.hwnd, ID_ANIM, 110, None); }
            }
        }
    }

    fn tick(&mut self) {
        // full-screen apps and games
        let fs = self.s.hide_fullscreen && sys::foreground_fullscreen(self.hwnd);
        if fs != self.hidden_fs { self.hidden_fs = fs; self.apply_visibility(); }
        if let Some((_, t)) = &self.alert { if t.elapsed().as_secs() >= 6 { self.alert = None; self.alert_icon = None; self.update_pill_target(); } }
        self.wallpaper_tick();
        // reminders
        let now = data::now_key();
        let mut due = Vec::new();
        for r in self.d.reminders.iter_mut() { if !r.done && !r.notified && r.when <= now { r.notified = true; due.push(r.text.clone()); } }
        if !due.is_empty() {
            self.d.save();
            for t in &due { self.notify("Reminder", t); }
            self.alert = Some((due.join(" · "), Instant::now()));
            self.update_pill_target();
        }
        // timer
        if self.timer.running {
            if let Some(end) = self.timer.end_at {
                let left = end.saturating_duration_since(Instant::now()).as_secs_f32().ceil() as u32;
                self.timer.left = left;
                if left == 0 {
                    self.timer.running = false;
                    if self.timer.mode == "Focus" { self.timer.sessions += 1; }
                    let msg = if self.timer.mode == "Focus" { "Focus session done. Take a short break." } else { "Time is up" };
                    self.notify("Asmo", msg);
                    self.alert = Some((msg.to_string(), Instant::now()));
                    self.timer.left = self.timer.total;
                    self.update_pill_target();
                }
            }
        }
        if self.is_open() {
            if self.tab == Tab::Controls { self.vol = sys::volume(); }
            if self.tab == Tab::Settings { self.mem_mb = mem_mb(); }
            self.render();
        } else {
            let t = self.pill_text();
            if t != self.last_pill_text || self.timer.running { self.last_pill_text = t; self.render(); }
        }
        // faster ticks while lyrics are on screen
        let fast = self.is_open() && self.tab == Tab::Music && self.m.playing;
        unsafe { SetTimer(self.hwnd, ID_TICK, if fast { 250 } else { 1000 }, None); }
    }

    pub fn pill_text(&self) -> String {
        if let Some((a, _)) = &self.alert { return a.clone(); }
        if self.timer.running { return format!("{} · {}", self.timer.mode, fmt_dur(self.timer.left as f64)); }
        if self.m.has() { return format!("{}{}", self.m.title, if self.m.playing { "" } else { " (paused)" }); }
        clock_text(self.s.use24h, true)
    }

    fn apply_visibility(&mut self) {
        unsafe {
            if let Some(d) = &self.dock { d.show(!(self.hidden_user || self.hidden_fs)); }
            if self.hidden_user || self.hidden_fs { let _ = ShowWindow(self.hwnd, SW_HIDE); }
            else { let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE); let _ = SetWindowPos(self.hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); self.render(); }
        }
    }

    pub fn notify(&self, title: &str, body: &str) {
        unsafe {
            let mut nid = tray_data(self.hwnd);
            nid.uFlags = NIF_INFO;
            copy_w(&mut nid.szInfoTitle, title);
            copy_w(&mut nid.szInfo, body);
            nid.dwInfoFlags = NIIF_USER | NIIF_LARGE_ICON;
            let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
        }
    }

    pub fn media_cmd(&mut self, c: Cmd) {
        if let Cmd::Toggle = c { if let Ok(mut g) = self.media.lock() { g.playing = !g.playing; } }
        let _ = self.media_tx.send(c);
    }

    pub fn fetch_weather(&self) {
        if let (Some(lat), Some(lon)) = (self.s.lat, self.s.lon) {
            let w = self.weather.clone();
            let h = self.hwnd.0 as isize;
            std::thread::spawn(move || {
                if let Some(x) = net::weather(lat, lon) { if let Ok(mut g) = w.lock() { *g = Some(x); } }
                unsafe { let _ = PostMessageW(HWND(h as _), WM_APP_REDRAW, WPARAM(0), LPARAM(0)); }
            });
        }
    }
    fn on_media(&mut self) {
        self.m = self.media.lock().map(|g| g.clone()).unwrap_or_default();
        if self.m.art_gen != self.art_gen {
            self.art_gen = self.m.art_gen;
            self.art = self.m.art.as_ref().and_then(|b| self.g.image(b, 300));
        }
        let key = self.m.key();
        if self.s.lyrics && self.m.has() && key != self.lyr_key {
            self.lyr_key = key.clone();
            self.lyr_manual_until = None;
            if let Ok(mut l) = self.lyrics.lock() { *l = (String::from("loading"), Lyrics::None); }
            let (title, artist, dur) = (self.m.title.clone(), self.m.artist.clone(), self.m.duration);
            let store = self.lyrics.clone();
            let h = self.hwnd.0 as isize;
            std::thread::spawn(move || {
                let l = net::lyrics(&title, &artist, dur);
                if let Ok(mut g) = store.lock() { *g = (key, l); }
                unsafe { let _ = PostMessageW(HWND(h as _), WM_APP_REDRAW, WPARAM(0), LPARAM(0)); }
            });
        }
        self.update_pill_target();
        if let Ok(mut v) = self.phone.view.lock() { v.media = self.m.clone(); }
        // the closed pill's music bars run on a slow timer; make sure it is going when music plays
        if !self.is_open() && self.m.playing { self.start_anim(); }
        self.render();
    }

    // ------------------------------------------------------------ input
    fn hit(&self, x: f32, y: f32) -> Option<Act> { self.hits.iter().rev().find(|(r, _)| r.contains(x, y)).map(|(_, a)| *a) }
    fn to_dip(&self, l: LPARAM) -> (f32, f32) {
        let x = (l.0 & 0xffff) as i16 as f32 / self.scale + self.view_x;
        let y = ((l.0 >> 16) & 0xffff) as i16 as f32 / self.scale;
        (x, y)
    }
    fn mouse_move(&mut self, l: LPARAM) {
        if !self.tracking {
            let mut t = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.hwnd, dwHoverTime: 0 };
            unsafe { let _ = TrackMouseEvent(&mut t); }
            self.tracking = true;
        }
        unsafe { let _ = KillTimer(self.hwnd, ID_CLOSE); }
        self.mouse = self.to_dip(l);
        if !self.is_open() || self.open_to < 1.0 { self.open(); return; }
        if let Some(d) = self.down { if d == Act::Volume || d == Act::Seek { self.drag(d); return; } }
        if let Some((id, x0, y0)) = self.press {
            if (self.mouse.0 - x0).abs() + (self.mouse.1 - y0).abs() > 6.0 {
                self.press = None; self.down = None;
                if let Some(f) = self.d.shelf.iter().find(|f| f.id == id) { let p = f.path.clone(); dnd::drag_out(&p); }
                self.tracking = false;
                unsafe { SetTimer(self.hwnd, ID_CLOSE, 1500, None); }
                return;
            }
        }
        let h = self.hit(self.mouse.0, self.mouse.1);
        if h != self.hover { self.hover = h; self.render(); }
    }
    fn drag(&mut self, a: Act) {
        if let Some((r, _)) = self.hits.iter().find(|(_, x)| *x == a) {
            let f = ((self.mouse.0 - r.x) / r.w).clamp(0.0, 1.0);
            match a {
                Act::Volume => { sys::set_volume(f); self.vol = Some((f, self.vol.map(|v| v.1).unwrap_or(false))); }
                Act::Seek => { if self.m.duration > 0.0 { if let Ok(mut g) = self.media.lock() { g.position = f as f64 * g.duration; g.updated_ms = media::now_ms(); } } }
                _ => {}
            }
            self.render();
        }
    }
    fn button_down(&mut self, l: LPARAM) {
        self.mouse = self.to_dip(l);
        self.down = self.hit(self.mouse.0, self.mouse.1);
        if let Some(a @ (Act::Volume | Act::Seek)) = self.down { unsafe { SetCapture(self.hwnd); } self.drag(a); }
        self.press = match self.down { Some(Act::ShelfOpen(id)) => Some((id, self.mouse.0, self.mouse.1)), _ => None };
    }
    fn button_up(&mut self, l: LPARAM) {
        self.mouse = self.to_dip(l);
        let d = self.down.take();
        self.press = None;
        unsafe { let _ = ReleaseCapture(); }
        if d == Some(Act::Seek) { let p = self.media.lock().map(|g| g.position).unwrap_or(0.0); self.media_cmd(Cmd::Seek(p)); return; }
        if d == Some(Act::Volume) { return; }
        let h = self.hit(self.mouse.0, self.mouse.1);
        if h.is_some() && h == d { self.act(h.unwrap()); }
    }
    fn wheel(&mut self, w: WPARAM) {
        let delta = ((w.0 >> 16) & 0xffff) as i16 as f32 / 120.0;
        match self.hover {
            Some(Act::Lyrics) => { self.lyr_offset -= delta * 40.0; self.lyr_manual_until = Some(Instant::now()); self.render(); }
            Some(Act::ClipList) | Some(Act::ClipCopy(_)) | Some(Act::ClipDel(_)) => { self.clip_scroll = (self.clip_scroll - delta * 60.0).max(0.0); self.render(); }
            Some(Act::NotifList) | Some(Act::NotifOpen(_)) | Some(Act::NotifDel(_)) => { self.notif_scroll = (self.notif_scroll - delta * 60.0).max(0.0); self.render(); }
            Some(Act::WallList) | Some(Act::WallLib(_)) | Some(Act::WallGen(_)) | Some(Act::WallDel(_)) => { self.lib_scroll = (self.lib_scroll - delta * 60.0).max(0.0); self.render(); }
            Some(Act::ShelfList) | Some(Act::ShelfOpen(_)) | Some(Act::ShelfDel(_)) => { self.shelf_scroll = (self.shelf_scroll - delta * 60.0).max(0.0); self.render(); }
            Some(Act::Volume) | Some(Act::Mute) => { let v = self.vol.map(|v| v.0).unwrap_or(0.5) + delta * 0.02; sys::set_volume(v); self.vol = sys::volume(); self.render(); }
            _ => {}
        }
    }

    fn act(&mut self, a: Act) {
        match a {
            Act::Tab(t) => {
                if self.tab == Tab::Wallpaper && t != Tab::Wallpaper {
                    self.lib_bmps.clear();
                    if let Ok(mut th) = self.lib_thumbs.lock() { th.retain(|_, v| v.is_none()); }
                }
                self.tab = t;
                if t == Tab::Controls { self.vol = sys::volume(); }
                if t == Tab::Settings { self.mem_mb = mem_mb(); }
                if t == Tab::Shelf { self.refresh_qr(); }
                if t == Tab::Wallpaper { self.refresh_library(); }
                if t == Tab::Calendar && self.cal_sel.0 == 0 { let (y, m, d, _, _) = data::now(); self.cal_sel = (y, m, d); self.cal_month = (y, m); }
                self.lyr_manual_until = None;
            }
            Act::Media(0) => self.media_cmd(Cmd::Prev),
            Act::Media(1) => self.media_cmd(Cmd::Toggle),
            Act::Media(_) => self.media_cmd(Cmd::Next),
            Act::Mute => { sys::toggle_mute(); self.vol = sys::volume(); }
            Act::Tile(i) => self.tile(i),
            Act::Search => {
                self.close();
                if let Some(q) = sys::prompt("Asmo", "Search the web", "", self.scale) {
                    let url = if q.starts_with("http://") || q.starts_with("https://") { q } else { format!("https://www.google.com/search?q={}", net::enc(&q)) };
                    sys::open(&url);
                }
            }
            Act::City => {
                self.close();
                let cur = self.s.city.clone();
                if let Some(name) = sys::prompt("Asmo", "Your city, for the weather", &cur, self.scale) {
                    if let Some((label, lat, lon)) = net::geocode(&name) {
                        self.s.city = label; self.s.lat = Some(lat); self.s.lon = Some(lon); self.save(); self.fetch_weather();
                    } else {
                        self.notify("Asmo", "City not found, or no internet connection.");
                    }
                }
            }
            Act::Toggle(0) => { self.s.use24h = !self.s.use24h; self.save(); }
            Act::Toggle(1) => { self.s.lyrics = !self.s.lyrics; self.save(); self.lyr_key.clear(); self.on_media(); }
            Act::Toggle(2) => { self.s.hide_fullscreen = !self.s.hide_fullscreen; self.save(); }
            Act::Toggle(3) => { self.autostart = !self.autostart; sys::set_autostart(self.autostart); }
            Act::Toggle(_) => {
                self.s.phone = !self.s.phone; self.save();
                if self.s.phone { self.phone.start(self.hwnd, WM_APP_PHONE, self.media_tx.clone()); self.refresh_qr(); }
                if !self.s.phone || self.phone.running { self.notify("Asmo", if self.s.phone { "Phone transfer is on" } else { "Phone transfer turns off when Asmo restarts" }); }
            }
            Act::CalPrev => { let (y, m) = self.cal_month; self.cal_month = if m == 1 { (y - 1, 12) } else { (y, m - 1) }; }
            Act::CalNext => { let (y, m) = self.cal_month; self.cal_month = if m == 12 { (y + 1, 1) } else { (y, m + 1) }; }
            Act::CalDay(y, m, d) => { self.cal_sel = (y, m, d); self.cal_month = (y, m); }
            Act::RemAdd => {
                let (y, m, d) = self.cal_sel;
                self.close();
                let label = format!("Reminder for {}/{}: type a time and text, e.g. 14:30 Call Rahim", d, m);
                if let Some(t) = sys::prompt("Asmo", &label, "", self.scale) {
                    let (time, text) = data::parse_reminder(&t);
                    let (h, mi) = time.unwrap_or_else(|| { let (_, _, _, h, _) = data::now(); ((h + 1).min(23), 0) });
                    let id = self.d.id();
                    let when = data::key(y, m, d, h, mi);
                    self.d.reminders.push(data::Reminder { id, text: text.chars().take(200).collect(), when, done: false, notified: when < data::now_key() });
                    self.d.reminders.sort_by_key(|r| r.when);
                    self.d.save();
                }
            }
            Act::RemToggle(id) => { if let Some(r) = self.d.reminders.iter_mut().find(|r| r.id == id) { r.done = !r.done; } self.d.save(); }
            Act::RemDel(id) => { self.d.reminders.retain(|r| r.id != id); self.d.save(); }
            Act::ClipCopy(id) => {
                if let Some(c) = self.d.clipboard.iter().find(|c| c.id == id) {
                    let t = c.text.clone();
                    self.ignore_clip = 1;
                    if clip::write(self.hwnd, &t) { self.flash = Some((id, Instant::now())); } else { self.ignore_clip = 0; }
                }
            }
            Act::ClipDel(id) => { self.d.clipboard.retain(|c| c.id != id); self.d.save(); self.sync_phone(); }
            Act::ClipClear => { self.d.clipboard.clear(); self.clip_scroll = 0.0; self.d.save(); self.sync_phone(); }
            Act::ShelfOpen(id) => { if let Some(f) = self.d.shelf.iter().find(|f| f.id == id) { let p = f.path.clone(); sys::open(&p); } }
            Act::ShelfDel(id) => { self.d.shelf.retain(|f| f.id != id); self.d.save(); self.sync_phone(); }
            Act::ShelfClear => { self.d.shelf.clear(); self.shelf_scroll = 0.0; self.d.save(); self.sync_phone(); }
            Act::ShelfReceived => { let dir = phone::received_dir(); let _ = std::fs::create_dir_all(&dir); sys::open(&dir.display().to_string()); }
            Act::ClipList | Act::ShelfList => {}
            Act::DockToggle(0) => { self.s.dock = !self.s.dock; self.save(); self.apply_dock(); }
            Act::DockToggle(1) => { self.s.hide_taskbar = !self.s.hide_taskbar; self.save(); self.apply_taskbar(); }
            Act::DockToggle(2) => { self.s.dock_magnify = !self.s.dock_magnify; self.save(); self.dock_render(); }
            Act::DockToggle(_) => { self.s.dock_reserve = !self.s.dock_reserve; self.save(); self.dock_render(); }
            Act::DockSize(n) => { self.s.dock_size = n; self.save(); self.dock_render(); }
            Act::Look(on) => { self.s.glass = on; self.save(); self.apply_glass(); }
            Act::WidgetOn(i) => { if let Some(v) = self.s.widgets_on.get_mut(i) { *v = !*v; } self.save(); self.apply_widgets(); }
            Act::WidgetStyle(n) => { self.s.widget_style = n.min(2); self.save(); self.widgets_update(true); }
            Act::WidgetSize(n) => { self.s.widget_size = n.min(2); self.save(); if let Some(w) = self.widgets.as_mut() { let s = self.s.clone(); w.relayout(&s); } self.widgets_update(true); }
            Act::WallGen(i) => self.start_wallpaper(2, wallpaper::GENERATED[i.min(1)].to_string()),
            Act::WallLib(i) => {
                if let Some(e) = self.lib.get(i).cloned() {
                    if e.video { self.start_wallpaper(1, e.path); }
                    else {
                        // a picture: becomes the normal Windows wallpaper
                        self.stop_wallpaper(false);
                        if self.s.wall_prev.is_empty() { self.s.wall_prev = wallpaper::current_wallpaper(); }
                        if wallpaper::set_wallpaper(&e.path) { self.s.wall_kind = 3; self.s.wall_path = e.path; }
                        self.save();
                    }
                }
            }
            Act::WallDel(i) => {
                if let Some(e) = self.lib.get(i).cloned() {
                    if self.s.wall_path == e.path && self.s.wall_kind == 1 { self.stop_wallpaper(true); }
                    if library::remove(&e.path) { self.lib.retain(|x| x.path != e.path); self.lib_bmps.remove(&e.path); }
                }
            }
            Act::WallAdd => {
                self.close();
                let files = library::pick_files();
                if !files.is_empty() { self.lib_busy = true; library::import(files, self.hwnd.0 as isize, WM_APP_LIBRARY, self.lib_import.clone()); }
            }
            Act::WallFolder => { let d = library::folder(); let _ = std::fs::create_dir_all(&d); sys::open(&d.display().to_string()); }
            Act::WallStop => self.stop_wallpaper(true),
            Act::WallFit(f) => { self.s.wall_fit = f.min(2); self.save(); if let Some(w) = self.wall.as_mut() { w.set_fit(f.min(2)); } }
            Act::WallToggle(0) => { self.s.wall_sound = !self.s.wall_sound; self.save(); if let Some(w) = &self.wall { w.set_sound(self.s.wall_sound); } }
            Act::WallToggle(1) => { self.s.wall_pause_max = !self.s.wall_pause_max; self.save(); }
            Act::WallToggle(_) => { self.s.wall_pause_battery = !self.s.wall_pause_battery; self.save(); }
            Act::WallList => {}
            Act::NotifOpen(id) => {
                let aumid = self.notifs.lock().ok().and_then(|s| s.items.iter().find(|n| n.id == id).map(|n| n.aumid.clone())).unwrap_or_default();
                if !aumid.is_empty() { sys::open(&format!("shell:AppsFolder\\{}", aumid)); }
            }
            Act::NotifDel(id) => {
                if let Ok(mut s) = self.notifs.lock() { s.items.retain(|n| n.id != id); }
                if let Some(tx) = &self.notif_tx { let _ = tx.send(notif::Cmd::Remove(id)); }
            }
            Act::NotifClear => {
                if let Ok(mut s) = self.notifs.lock() { s.items.clear(); }
                if let Some(tx) = &self.notif_tx { let _ = tx.send(notif::Cmd::Clear); }
                self.notif_scroll = 0.0;
            }
            Act::NotifList => {}
            Act::NotifToggle(0) => { self.s.notif_on = !self.s.notif_on; self.save(); self.apply_notifs(); }
            Act::NotifToggle(1) => { self.s.notif_popup = !self.s.notif_popup; self.save(); }
            Act::NotifToggle(_) => { self.s.notif_private = !self.s.notif_private; self.save(); }
            Act::NotifPrivacy => sys::open("ms-settings:privacy-notifications"),
            Act::NotifRetry => notif::request_access(&self.notifs, self.hwnd.0 as isize, WM_APP_NOTIF),
            Act::WidgetLock => { self.s.widget_lock = !self.s.widget_lock; self.save(); }
            Act::WidgetSeconds => { self.s.widget_seconds = !self.s.widget_seconds; self.save(); self.widgets_update(true); }
            Act::WidgetReset => { self.s.widget_pos = vec![None; widgets::COUNT]; self.save(); if let Some(w) = self.widgets.as_mut() { let s = self.s.clone(); w.relayout(&s); } self.widgets_update(true); }
            Act::Tint(t) => { self.s.glass_tint = t.min(2); self.save(); self.apply_glass(); self.widgets_update(true); }
            Act::Accent(i) => { self.s.accent = i; self.save(); self.dock_render(); self.widgets_update(true); }
            Act::Preset(i) => {
                let (m, mode) = [(25, "Focus"), (50, "Focus"), (5, "Break"), (15, "Break")][i.min(3)];
                self.timer.preset = i; self.set_timer(m * 60, mode);
            }
            Act::TimerMinus => { self.timer.custom = self.timer.custom.saturating_sub(5).max(5); }
            Act::TimerPlus => { self.timer.custom = (self.timer.custom + 5).min(600); }
            Act::TimerSet => { self.timer.preset = 99; let m = self.timer.custom; self.set_timer(m * 60, "Timer"); }
            Act::TimerStart => {
                if self.timer.running { self.timer.running = false; self.timer.end_at = None; }
                else { if self.timer.left == 0 { self.timer.left = self.timer.total; } self.timer.running = true; self.timer.end_at = Some(Instant::now() + std::time::Duration::from_secs(self.timer.left as u64)); }
                self.update_pill_target();
            }
            Act::TimerReset => { let (t, m) = (self.timer.total, self.timer.mode); self.set_timer(t, m); }
            Act::Seek | Act::Volume | Act::Lyrics => {}
        }
        self.render();
    }
    // ------------------------------------------------------------ Windows notifications
    pub fn apply_notifs(&mut self) {
        if self.s.notif_on && self.notif_tx.is_none() {
            notif::request_access(&self.notifs, self.hwnd.0 as isize, WM_APP_NOTIF);
            let (tx, rx) = channel();
            notif::spawn(self.notifs.clone(), rx, self.hwnd.0 as isize, WM_APP_NOTIF);
            self.notif_tx = Some(tx);
        } else if !self.s.notif_on {
            self.notif_tx = None; // the watcher stops when its channel closes
            if let Ok(mut s) = self.notifs.lock() { s.items.clear(); s.fresh.clear(); }
        }
    }
    /// The app's logo for a notification, made into a bitmap once.
    pub fn notif_icon(&mut self, aumid: &str) -> Option<ID2D1Bitmap> {
        if let Some(b) = self.notif_icons.get(aumid) { return b.clone(); }
        let bytes = self.notifs.lock().ok()?.logos.get(aumid).cloned()?;
        let b = bytes.and_then(|v| self.g.image(&v, 64));
        self.notif_icons.insert(aumid.to_string(), b.clone());
        b
    }
    fn on_notif(&mut self) {
        let fresh: Vec<notif::Notif> = self.notifs.lock().map(|mut s| s.fresh.drain(..).collect()).unwrap_or_default();
        if let Some(n) = fresh.last() {
            if self.s.notif_popup && !self.hidden_fs && !self.hidden_user {
                let text = if self.s.notif_private { format!("New message from {}", n.app) }
                    else if n.body.is_empty() { format!("{}: {}", n.app, n.title) }
                    else { format!("{}: {} — {}", n.title, n.body, n.app).chars().take(140).collect() };
                self.alert = Some((text, Instant::now()));
                self.alert_icon = Some(n.aumid.clone());
                self.update_pill_target();
            }
        }
        self.render();
    }

    // ------------------------------------------------------------ live wallpaper
    pub fn refresh_library(&mut self) {
        self.lib = library::scan();
        let paths: Vec<String> = self.lib.iter().map(|e| e.path.clone()).collect();
        library::make_thumbs(paths, self.lib_thumbs.clone(), self.hwnd.0 as isize, WM_APP_REDRAW);
    }
    /// Thumbnail bitmap for a library file, once it has been made.
    pub fn lib_thumb(&mut self, path: &str) -> Option<ID2D1Bitmap> {
        if let Some(b) = self.lib_bmps.get(path) { return Some(b.clone()); }
        let raw = self.lib_thumbs.lock().ok()?.get(path).cloned().flatten()?;
        let b = self.g.bitmap_from_bgra(raw.0, raw.1, &raw.2)?;
        self.lib_bmps.insert(path.to_string(), b.clone());
        Some(b)
    }
    /// kind 1 = a video file, 2 = one of Asmo's animated wallpapers (by name).
    pub fn start_wallpaper(&mut self, kind: u8, what: String) {
        if self.wall.is_none() {
            let inst: HINSTANCE = unsafe { GetModuleHandleW(None).map(|m| m.into()).unwrap_or_default() };
            match unsafe { wallpaper::Live::new(inst, self.s.wall_fit) } {
                Ok(w) => self.wall = Some(Box::new(w)),
                Err(_) => { self.notify("Asmo", "Couldn't start the live wallpaper."); return; }
            }
        }
        // a picture set here before: put the earlier Windows wallpaper back underneath
        if self.s.wall_kind == 3 && !self.s.wall_prev.is_empty() { let p = std::mem::take(&mut self.s.wall_prev); wallpaper::set_wallpaper(&p); }
        let w = self.wall.as_mut().unwrap();
        let r = unsafe {
            if kind == 1 { w.play_video(&what, self.s.wall_sound) }
            else { w.play_generated(wallpaper::GENERATED.iter().position(|g| *g == what).unwrap_or(0)) }
        };
        if r.is_err() { w.error = Some("This wallpaper couldn't be started.".into()); }
        self.wall_pause = None;
        self.s.wall_kind = kind; self.s.wall_path = what;
        self.save();
    }
    pub fn stop_wallpaper(&mut self, forget: bool) {
        if let Some(mut w) = self.wall.take() { w.destroy(); }
        if forget {
            if self.s.wall_kind == 3 && !self.s.wall_prev.is_empty() { let p = std::mem::take(&mut self.s.wall_prev); wallpaper::set_wallpaper(&p); }
            self.s.wall_kind = 0; self.s.wall_path.clear(); self.save();
        }
    }
    fn wallpaper_tick(&mut self) {
        let own = [self.hwnd];
        let reason = if self.wall.is_some() { wallpaper::pause_reason(self.s.wall_pause_max, self.s.wall_pause_battery, &own) } else { None };
        if let Some(w) = self.wall.as_mut() { w.set_paused(reason.is_some()); }
        if reason != self.wall_pause { self.wall_pause = reason; if self.is_open() && self.tab == Tab::Wallpaper { self.render(); } }
    }

    // ------------------------------------------------------------ desktop widgets
    pub fn apply_widgets(&mut self) {
        while self.s.widgets_on.len() < widgets::COUNT { self.s.widgets_on.push(false); }
        while self.s.widget_pos.len() < widgets::COUNT { self.s.widget_pos.push(None); }
        let any = self.s.widgets_on.iter().any(|b| *b);
        if any && self.widgets.is_none() {
            let inst: HINSTANCE = unsafe { GetModuleHandleW(None).map(|m| m.into()).unwrap_or_default() };
            if let Ok(w) = widgets::Widgets::new(inst) { self.widgets = Some(Box::new(w)); }
        }
        if let Some(w) = self.widgets.as_mut() {
            let s = self.s.clone();
            w.sync(&s);
            if !any { w.destroy(); self.widgets = None; }
        }
        self.widgets_update(true);
    }
    pub fn widgets_update(&mut self, force: bool) {
        if self.widgets.is_none() { return; }
        let m = self.media.lock().map(|g| g.clone()).unwrap_or_default();
        let ctx = widgets::Ctx {
            s: &self.s, m: &m,
            weather: self.weather.lock().ok().and_then(|g| g.clone()),
            reminder_days: self.d.reminders.iter().filter(|r| !r.done).map(|r| data::day_of(r.when)).collect(),
            accent: ACCENTS[self.s.accent.min(ACCENTS.len() - 1)],
        };
        let w = self.widgets.as_mut().unwrap();
        w.update(&ctx, m.art.as_deref(), m.art_gen, force);
    }
    /// A widget was clicked.
    fn widget_act(&mut self, a: widgets::WAct) {
        match a {
            widgets::WAct::Media(0) => self.media_cmd(Cmd::Prev),
            widgets::WAct::Media(1) => self.media_cmd(Cmd::Toggle),
            widgets::WAct::Media(_) => self.media_cmd(Cmd::Next),
            widgets::WAct::TaskManager => sys::open("taskmgr.exe"),
            widgets::WAct::OpenTab(t) => {
                self.hidden_user = false; self.apply_visibility();
                self.tab = match t { 1 => Tab::Music, 2 => Tab::Calendar, _ => Tab::Home };
                if self.tab == Tab::Calendar { let (y, m, d, _, _) = data::now(); self.cal_sel = (y, m, d); self.cal_month = (y, m); }
                self.open();
                unsafe { SetTimer(self.hwnd, ID_CLOSE, 4000, None); }
            }
        }
        self.widgets_update(true);
    }
    fn widget_menu(&mut self, h: HWND) {
        let Some(kind) = self.widgets.as_ref().and_then(|w| w.kind_of(h)) else { return };
        unsafe {
            let m = CreatePopupMenu().unwrap_or_default();
            let _ = AppendMenuW(m, MF_STRING | if self.s.widget_lock { MF_CHECKED } else { MF_UNCHECKED }, 1, w!("Lock widget positions"));
            let _ = AppendMenuW(m, MF_STRING, 2, w!("Hide this widget"));
            let _ = AppendMenuW(m, MF_SEPARATOR, 0, PCWSTR::null());
            let _ = AppendMenuW(m, MF_STRING, 3, w!("Widget settings…"));
            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let _ = SetForegroundWindow(h);
            let cmd = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, pt.x, pt.y, 0, h, None).0;
            let _ = PostMessageW(h, WM_NULL, WPARAM(0), LPARAM(0));
            let _ = DestroyMenu(m);
            match cmd {
                1 => { self.s.widget_lock = !self.s.widget_lock; self.save(); }
                2 => { if let Some(v) = self.s.widgets_on.get_mut(kind) { *v = false; } self.save(); self.apply_widgets(); }
                3 => { self.hidden_user = false; self.apply_visibility(); self.tab = Tab::Widgets; self.open(); }
                _ => {}
            }
        }
    }

    /// Switch between the solid and glass looks on every Asmo window.
    pub fn apply_glass(&mut self) {
        let level = if self.s.glass { self.s.glass_tint.min(2) + 1 } else { 0 };
        ui::GLASS.store(level, std::sync::atomic::Ordering::Relaxed);
        sys::set_blur(self.hwnd, self.s.glass);
        if !self.s.glass { sys::set_shapes(self.hwnd, &[]); }
        self.shapes.clear();
        if let Some(d) = self.dock.as_mut() { d.set_glass(self.s.glass); }
        self.render();
        self.dock_render();
    }

    // ------------------------------------------------------------ dock
    pub fn apply_dock(&mut self) {
        if self.s.dock && self.dock.is_none() {
            if !self.d.pins_ready { let mut id = self.d.next_id; self.d.pins = dock::default_pins(&mut id); self.d.next_id = id; self.d.pins_ready = true; self.d.save(); }
            let inst: HINSTANCE = unsafe { GetModuleHandleW(None).map(|m| m.into()).unwrap_or_default() };
            if let Ok(mut d) = dock::Dock::new(inst) { d.set_glass(self.s.glass); self.dock = Some(Box::new(d)); }
            self.dock_render();
        } else if !self.s.dock {
            if let Some(mut d) = self.dock.take() { d.destroy(); }
        }
        self.apply_taskbar();
    }
    /// Auto-hide the Windows taskbar while the dock is on; put it back otherwise.
    pub fn apply_taskbar(&mut self) {
        let want = self.s.dock && self.s.hide_taskbar;
        if want {
            if self.s.tb_orig.is_none() { self.s.tb_orig = Some(dock::taskbar_state()); self.save(); }
            dock::set_taskbar_state(self.s.tb_orig.unwrap_or(0) | dock::ABS_AUTOHIDE);
        } else if let Some(orig) = self.s.tb_orig.take() {
            dock::set_taskbar_state(orig);
            self.save();
        }
    }
    pub fn dock_render(&mut self) {
        let (s, pins, ac) = (self.s.clone(), self.d.pins.clone(), self.accent());
        if self.hidden_user || self.hidden_fs { return; }
        if let Some(d) = self.dock.as_mut() { d.render(&s, &pins, ac); }
    }
    fn dock_act(&mut self, a: dock::DockAct) {
        match a {
            dock::DockAct::PinPaths(paths) => {
                for p in paths {
                    if self.d.pins.iter().any(|x| x.path.eq_ignore_ascii_case(&p)) { continue; }
                    let dir = std::path::Path::new(&p).is_dir();
                    let name = std::path::Path::new(&p).file_stem().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| p.clone());
                    let id = self.d.id();
                    self.d.pins.push(data::Pin { id, kind: if dir { 1 } else { 0 }, path: p, name });
                }
            }
            dock::DockAct::PinExe(exe, name) => {
                if !self.d.pins.iter().any(|x| x.path.eq_ignore_ascii_case(&exe)) { let id = self.d.id(); self.d.pins.push(data::Pin { id, kind: 0, path: exe, name }); }
            }
            dock::DockAct::Unpin(id) => self.d.pins.retain(|p| p.id != id),
            dock::DockAct::Move(id, to) => {
                if let Some(i) = self.d.pins.iter().position(|p| p.id == id) {
                    let p = self.d.pins.remove(i);
                    let to = if to > i { to - 1 } else { to };
                    self.d.pins.insert(to.min(self.d.pins.len()), p);
                }
            }
            dock::DockAct::OpenSettings => { self.hidden_user = false; self.apply_visibility(); self.tab = Tab::Settings; self.mem_mb = mem_mb(); self.open(); return; }
        }
        self.d.save();
        self.dock_render();
    }

    pub fn sync_phone(&self) {
        if let Ok(mut v) = self.phone.view.lock() {
            v.shelf = self.d.shelf.iter().map(|f| (f.id, f.path.clone(), f.name.clone(), f.size)).collect();
            v.clip = self.d.clipboard.first().map(|c| c.text.clone()).unwrap_or_default();
            v.media = self.media.lock().map(|g| g.clone()).unwrap_or_default();
        }
    }
    pub fn refresh_qr(&mut self) {
        if !self.phone.running { self.qr = None; return; }
        let url = self.phone.url();
        if self.qr.as_ref().map(|q| q.0 != url).unwrap_or(true) {
            self.qr = qrcodegen::QrCode::encode_text(&url, qrcodegen::QrCodeEcc::Medium).ok().map(|q| (url, q));
        }
    }
    /// The shell icon for a file, cached as a bitmap.
    pub fn file_bitmap(&mut self, path: &str) -> Option<ID2D1Bitmap> {
        if let Some(b) = self.icons.get(path) { return b.clone(); }
        let b = sys::file_icon(path).and_then(|h| { let b = self.g.icon_bitmap(h); sys::destroy_icon(h); b });
        if self.icons.len() > 200 { self.icons.clear(); }
        self.icons.insert(path.to_string(), b.clone());
        b
    }
    fn on_clipboard(&mut self) {
        if self.ignore_clip > 0 { self.ignore_clip = 0; return; }
        if let Some(t) = clip::read(self.hwnd) {
            if self.d.add_clip(t) { self.d.save(); self.sync_phone(); if self.is_open() && self.tab == Tab::Clipboard { self.render(); } }
        }
    }
    fn on_drop(&mut self) {
        let evs: Vec<dnd::DropEvent> = self.drops.lock().map(|mut q| q.drain(..).collect()).unwrap_or_default();
        let mut added = false;
        for e in evs {
            match e {
                dnd::DropEvent::Enter => { if !(self.is_open() && self.tab == Tab::Wallpaper) { self.tab = Tab::Shelf; self.refresh_qr(); } self.open(); }
                dnd::DropEvent::Leave => {}
                dnd::DropEvent::Drop(paths) => {
                    if self.tab == Tab::Wallpaper { self.lib_busy = true; library::import(paths, self.hwnd.0 as isize, WM_APP_LIBRARY, self.lib_import.clone()); }
                    else { for p in paths { added |= self.d.add_shelf(&p); } }
                }
            }
        }
        if added { self.d.save(); self.sync_phone(); }
        self.tracking = false;
        unsafe { SetTimer(self.hwnd, ID_CLOSE, 2500, None); }
        self.render();
    }
    fn on_phone(&mut self) {
        let evs: Vec<phone::PhoneEvent> = self.phone.events.lock().map(|mut q| q.drain(..).collect()).unwrap_or_default();
        for e in evs {
            match e {
                phone::PhoneEvent::Text(t) => {
                    if clip::write(self.hwnd, &t) { self.notify("Text from phone", "Copied to your clipboard"); self.alert = Some(("Text from phone copied".into(), Instant::now())); }
                }
                phone::PhoneEvent::Files(paths) => {
                    for p in &paths { self.d.add_shelf(p); }
                    self.d.save(); self.sync_phone();
                    let msg = format!("{} file{} from phone, saved in Downloads\\Asmo", paths.len(), if paths.len() == 1 { "" } else { "s" });
                    self.notify("Asmo", &msg);
                    self.alert = Some((format!("{} file{} from phone", paths.len(), if paths.len() == 1 { "" } else { "s" }), Instant::now()));
                }
            }
        }
        self.update_pill_target();
        self.render();
    }
    fn set_timer(&mut self, secs: u32, mode: &'static str) {
        self.timer.running = false; self.timer.end_at = None; self.timer.total = secs; self.timer.left = secs; self.timer.mode = mode;
        self.update_pill_target();
    }
    fn tile(&mut self, i: usize) {
        match ui::TILES[i].1 {
            "darkmode" => { let dark = sys::toggle_dark(); self.notify("Asmo", if dark { "Windows is now in dark mode" } else { "Windows is now in light mode" }); }
            "lock" => sys::lock(),
            "taskmgr" => sys::open("taskmgr.exe"),
            "calc" => sys::open("calc.exe"),
            "explorer" => sys::open("explorer.exe"),
            uri => sys::open(uri),
        }
    }
}

pub fn fmt_dur(s: f64) -> String { let s = s.max(0.0) as u64; format!("{}:{:02}", s / 60, s % 60) }

pub fn clock_text(h24: bool, ampm: bool) -> String {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    if h24 { format!("{:02}:{:02}", t.wHour, t.wMinute) }
    else {
        let h = if t.wHour % 12 == 0 { 12 } else { t.wHour % 12 };
        format!("{}:{:02}{}", h, t.wMinute, if ampm { if t.wHour < 12 { " AM" } else { " PM" } } else { "" })
    }
}

fn mem_mb() -> f32 {
    use windows::Win32::System::ProcessStatus::*;
    use windows::Win32::System::Threading::GetCurrentProcess;
    unsafe {
        let mut c = PROCESS_MEMORY_COUNTERS_EX::default();
        c.cb = std::mem::size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32;
        if K32GetProcessMemoryInfo(GetCurrentProcess(), &mut c as *mut _ as *mut PROCESS_MEMORY_COUNTERS, c.cb).as_bool() {
            return c.PrivateUsage as f32 / 1048576.0;
        }
    }
    0.0
}

fn copy_w<const N: usize>(dst: &mut [u16; N], s: &str) {
    let w: Vec<u16> = s.encode_utf16().take(N - 1).collect();
    dst[..w.len()].copy_from_slice(&w);
    dst[w.len()] = 0;
}
fn tray_data(hwnd: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW { cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32, hWnd: hwnd, uID: 1, ..Default::default() }
}
unsafe fn add_tray(hwnd: HWND) {
    let mut nid = tray_data(hwnd);
    nid.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
    nid.uCallbackMessage = WM_APP_TRAY;
    let inst = GetModuleHandleW(None).unwrap_or_default();
    nid.hIcon = LoadImageW(inst, PCWSTR(1 as _), IMAGE_ICON, GetSystemMetrics(SM_CXSMICON), GetSystemMetrics(SM_CYSMICON), LR_DEFAULTCOLOR).map(|h| HICON(h.0)).unwrap_or_default();
    copy_w(&mut nid.szTip, "Asmo");
    let _ = Shell_NotifyIconW(NIM_ADD, &nid);
}
unsafe fn tray_menu(a: &mut App) {
    let menu = CreatePopupMenu().unwrap_or_default();
    let _ = AppendMenuW(menu, MF_STRING, 1, if a.hidden_user { w!("Show Asmo") } else { w!("Hide Asmo") });
    let _ = AppendMenuW(menu, MF_STRING, 4, w!("Settings…"));
    let _ = AppendMenuW(menu, MF_STRING | if a.autostart { MF_CHECKED } else { MF_UNCHECKED }, 2, w!("Start with Windows"));
    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null());
    let _ = AppendMenuW(menu, MF_STRING, 3, w!("Quit Asmo"));
    let mut pt = POINT::default();
    let _ = GetCursorPos(&mut pt);
    let _ = SetForegroundWindow(a.hwnd);
    let cmd = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN, pt.x, pt.y, 0, a.hwnd, None).0;
    let _ = PostMessageW(a.hwnd, WM_NULL, WPARAM(0), LPARAM(0));
    let _ = DestroyMenu(menu);
    match cmd {
        1 => { a.hidden_user = !a.hidden_user; a.apply_visibility(); }
        2 => { a.autostart = !a.autostart; sys::set_autostart(a.autostart); }
        3 => { let _ = DestroyWindow(a.hwnd); }
        4 => { a.hidden_user = false; a.apply_visibility(); a.tab = Tab::Settings; a.mem_mb = mem_mb(); a.open(); }
        _ => {}
    }
}

unsafe extern "system" fn wndproc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let a = match app() { Some(a) if a.hwnd == h => a, _ => return DefWindowProcW(h, msg, w, l) };
    match msg {
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_MOUSEMOVE => a.mouse_move(l),
        WM_MOUSELEAVE => { a.tracking = false; if a.down.is_none() { SetTimer(h, ID_CLOSE, 350, None); } if a.hover.take().is_some() { a.render(); } }
        WM_LBUTTONDOWN => a.button_down(l),
        WM_LBUTTONUP => a.button_up(l),
        WM_RBUTTONUP => {
            let (x, y) = a.to_dip(l);
            if let Some(Act::ShelfOpen(id)) = a.hit(x, y) {
                if let Some(f) = a.d.shelf.iter().find(|f| f.id == id) { let p = f.path.clone(); sys::reveal(&p); }
            }
        }
        WM_MOUSEWHEEL => a.wheel(w),
        WM_TIMER => match w.0 {
            ID_ANIM => a.anim_step(),
            ID_TICK => a.tick(),
            ID_CLOSE => { let _ = KillTimer(h, ID_CLOSE); a.close(); }
            ID_WEATHER => a.fetch_weather(),
            ID_WIDGETS => a.widgets_update(false),
            _ => {}
        },
        WM_APP_MEDIA => a.on_media(),
        WM_APP_REDRAW => { a.render(); a.widgets_update(false); }
        WM_CLIPBOARDUPDATE => a.on_clipboard(),
        WM_APP_DROP => a.on_drop(),
        WM_APP_PHONE => a.on_phone(),
        WM_APP_NOTIF => a.on_notif(),
        WM_APP_LIBRARY => {
            a.lib_busy = false;
            let n = a.lib_import.lock().ok().and_then(|mut g| g.take()).unwrap_or(0);
            a.refresh_library();
            a.notify("Asmo", &if n == 0 { "No wallpapers were added (only videos and pictures can be).".to_string() } else { format!("{} wallpaper{} added to your library", n, if n == 1 { "" } else { "s" }) });
            a.render();
        }
        WM_APP_TRAY => match (l.0 & 0xffff) as u32 {
            WM_LBUTTONUP => { a.hidden_user = !a.hidden_user; a.apply_visibility(); }
            WM_RBUTTONUP | WM_CONTEXTMENU => tray_menu(a),
            _ => {}
        },
        WM_DISPLAYCHANGE | WM_DPICHANGED | WM_SETTINGCHANGE => { a.place(); a.render(); if let Some(d) = a.dock.as_mut() { d.place(); } a.dock_render(); if let Some(w) = a.widgets.as_mut() { let s = a.s.clone(); w.relayout(&s); } a.widgets_update(true); }
        WM_ENDSESSION => { if let Some(mut d) = a.dock.take() { d.destroy(); } if let Some(orig) = a.s.tb_orig.take() { dock::set_taskbar_state(orig); a.save(); } }
        WM_DESTROY => {
            if let Some(mut w) = a.wall.take() { w.destroy(); }
            if let Some(mut w) = a.widgets.take() { w.destroy(); }
            if let Some(mut d) = a.dock.take() { d.destroy(); }
            if let Some(orig) = a.s.tb_orig.take() { dock::set_taskbar_state(orig); a.save(); }
            let _ = windows::Win32::System::Ole::RevokeDragDrop(h);
            let nid = tray_data(h);
            let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
            PostQuitMessage(0);
        }
        m if m == a.tray_msg && m != 0 => {
            add_tray(h);
            if a.wall.is_some() { if let Some(mut w) = a.wall.take() { w.destroy(); } let (k, p) = (a.s.wall_kind, a.s.wall_path.clone()); a.start_wallpaper(k, p); }
        }   // Explorer restarted: put the tray icon back
        _ => return DefWindowProcW(h, msg, w, l),
    }
    LRESULT(0)
}

pub unsafe extern "system" fn dock_proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let a = match app() { Some(a) => a, None => return DefWindowProcW(h, msg, w, l) };
    if a.dock.as_ref().map(|d| d.hwnd != h).unwrap_or(true) { return DefWindowProcW(h, msg, w, l); }
    let pins = a.d.pins.clone();
    match msg {
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_MOUSEMOVE => { if a.dock.as_mut().unwrap().mouse_move(l) { a.dock_render(); } }
        WM_MOUSELEAVE => { a.dock.as_mut().unwrap().mouse_leave(); a.dock_render(); }
        WM_LBUTTONDOWN => a.dock.as_mut().unwrap().button_down(l),
        WM_LBUTTONUP => { let r = a.dock.as_mut().unwrap().button_up(l, &pins); match r { Some(x) => a.dock_act(x), None => a.dock_render() } }
        WM_MBUTTONUP => a.dock.as_mut().unwrap().middle_click(l, &pins),
        WM_RBUTTONUP => { let r = a.dock.as_mut().unwrap().context_menu(l, &pins); if let Some(x) = r { a.dock_act(x); } }
        WM_TIMER => match w.0 {
            dock::ID_SCAN => { let _ = KillTimer(h, dock::ID_SCAN); if a.dock.as_mut().unwrap().scan(false) { a.dock_render(); a.dock.as_mut().unwrap().after_scan(&pins); } }
            dock::ID_POLL => { if a.dock.as_mut().unwrap().scan(true) { a.dock_render(); a.dock.as_mut().unwrap().after_scan(&pins); } }
            dock::ID_HOVER => { a.dock.as_mut().unwrap().hover_timer(); a.dock_render(); }
            dock::ID_POPCLOSE => { a.dock.as_mut().unwrap().popclose_timer(); a.dock_render(); }
            _ => {}
        },
        dock::WM_APP_DOCKSCAN => { SetTimer(h, dock::ID_SCAN, 120, None); }
        dock::WM_APP_DOCKDROP => { let p = a.dock.as_ref().unwrap().take_drops(); if !p.is_empty() { a.dock_act(dock::DockAct::PinPaths(p)); } }
        dock::WM_APP_APPBAR => { if w.0 as u32 == ABN_POSCHANGED as u32 { a.dock.as_mut().unwrap().appbar_changed(); a.dock_render(); } }
        _ => return DefWindowProcW(h, msg, w, l),
    }
    LRESULT(0)
}

pub unsafe extern "system" fn widget_proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let a = match app() { Some(a) => a, None => return DefWindowProcW(h, msg, w, l) };
    if a.widgets.as_ref().map(|x| !x.owns(h)).unwrap_or(true) { return DefWindowProcW(h, msg, w, l); }
    match msg {
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        // stay at the bottom of the stack: above the desktop, under every app window
        WM_WINDOWPOSCHANGING => {
            let wp = &mut *(l.0 as *mut WINDOWPOS);
            wp.hwndInsertAfter = HWND_BOTTOM;
            wp.flags &= !SWP_NOZORDER;
            return LRESULT(0);
        }
        WM_LBUTTONDOWN => a.widgets.as_mut().unwrap().button_down(h),
        WM_MOUSEMOVE => { let locked = a.s.widget_lock; a.widgets.as_mut().unwrap().mouse_move(locked); }
        WM_LBUTTONUP => {
            let locked = a.s.widget_lock;
            let r = a.widgets.as_mut().unwrap().button_up(h, l, locked);
            if let Some((kind, x, y)) = a.widgets.as_mut().unwrap().moved.take() {
                while a.s.widget_pos.len() < widgets::COUNT { a.s.widget_pos.push(None); }
                a.s.widget_pos[kind] = Some((x, y));
                a.save();
            }
            if let Some(act) = r { a.widget_act(act); }
        }
        WM_RBUTTONUP => a.widget_menu(h),
        _ => return DefWindowProcW(h, msg, w, l),
    }
    LRESULT(0)
}

pub unsafe extern "system" fn wall_proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let a = match app() { Some(a) => a, None => return DefWindowProcW(h, msg, w, l) };
    if a.wall.as_ref().map(|x| x.hwnd != h).unwrap_or(true) { return DefWindowProcW(h, msg, w, l); }
    match msg {
        WM_TIMER if w.0 == wallpaper::ID_FRAME => a.wall.as_mut().unwrap().frame(),
        wallpaper::WM_APP_WALLEVENT => { a.wall.as_mut().unwrap().on_event(w.0 as u32); if a.is_open() && a.tab == Tab::Wallpaper { a.render(); } }
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        _ => return DefWindowProcW(h, msg, w, l),
    }
    LRESULT(0)
}

pub unsafe extern "system" fn popup_proc(h: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    let a = match app() { Some(a) => a, None => return DefWindowProcW(h, msg, w, l) };
    if a.dock.as_ref().map(|d| d.popup != h).unwrap_or(true) { return DefWindowProcW(h, msg, w, l); }
    let pins = a.d.pins.clone();
    match msg {
        WM_MOUSEACTIVATE => return LRESULT(MA_NOACTIVATE as isize),
        WM_PAINT => a.dock.as_ref().unwrap().paint_popup(),
        WM_ERASEBKGND => return LRESULT(1),
        WM_MOUSEMOVE => a.dock.as_mut().unwrap().popup_move(l, &pins),
        WM_MOUSELEAVE => a.dock.as_mut().unwrap().popup_leave(),
        WM_LBUTTONUP => { a.dock.as_mut().unwrap().popup_click(l, &pins); a.dock_render(); }
        _ => return DefWindowProcW(h, msg, w, l),
    }
    LRESULT(0)
}

fn main() -> Result<()> {
    unsafe {
        let _single = CreateMutexW(None, true, w!("Local\\AsmoNativeSingleInstance"));
        if GetLastError() == ERROR_ALREADY_EXISTS { return Ok(()); }
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        windows::Win32::System::Ole::OleInitialize(None)?;

        let inst = GetModuleHandleW(None)?;
        let cls = w!("AsmoNotch");
        let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: inst.into(), lpszClassName: cls, hCursor: LoadCursorW(None, IDC_ARROW)?, ..Default::default() };
        RegisterClassW(&wc);
        let hwnd = CreateWindowExW(WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, cls, w!("Asmo"), WS_POPUP, 0, 0, 10, 10, None, None, inst, None)?;

        let media = Arc::new(Mutex::new(Media::default()));
        let (tx, rx) = channel();
        let s = load_settings();
        let mut a = Box::new(App {
            hwnd, g: Gfx::new()?, scale: 1.0, mon: RECT::default(), s,
            media: media.clone(), media_tx: tx, m: Media::default(), art: None, art_gen: 0,
            weather: Arc::new(Mutex::new(None)), lyrics: Arc::new(Mutex::new((String::new(), Lyrics::None))), lyr_key: String::new(), lyr_offset: 0.0, lyr_manual_until: None, lyr_heights: (String::new(), 0.0, Vec::new()),
            tab: Tab::Home, open_from: 0.0, open_to: 0.0, open_t: 0.0, anim_start: Instant::now(),
            pill_w: 200.0, pill_h: 34.0, pill_from: (200.0, 34.0), pill_target: (200.0, 34.0), pill_anim_start: Instant::now(),
            hits: Vec::new(), hover: None, mouse: (0.0, 0.0), down: None, tracking: false,
            timer: Timer { total: 1500, left: 1500, running: false, end_at: None, mode: "Focus", sessions: 0, preset: 0, custom: 30 },
            vol: None, alert: None, hidden_user: false, hidden_fs: false, last_pill_text: String::new(), view_x: 0.0,
            autostart: sys::autostart(), tray_msg: RegisterWindowMessageW(w!("TaskbarCreated")), mem_mb: 0.0, bars_t: 0.0,
            d: data::Data::load(), cal_month: (0, 0), cal_sel: (0, 0, 0), clip_scroll: 0.0, shelf_scroll: 0.0,
            icons: std::collections::HashMap::new(), drops: Arc::new(Mutex::new(Vec::new())), phone: phone::Phone::new(String::new()), qr: None,
            ignore_clip: 0, flash: None, press: None, dock: None,
            island_now: (R::new(0.0, 0.0, 0.0, 0.0), 0.0), shapes: Vec::new(), widgets: None,
            wall: None, wall_pause: None, lib: Vec::new(), lib_thumbs: Arc::new(Mutex::new(std::collections::HashMap::new())), lib_bmps: std::collections::HashMap::new(),
            lib_scroll: 0.0, lib_import: Arc::new(Mutex::new(None)), lib_busy: false,
            notifs: notif::new_state(), notif_tx: None, notif_icons: std::collections::HashMap::new(), notif_scroll: 0.0, alert_icon: None,
        });
        a.place();
        APP = Some(a);
        let a = app().unwrap();
        media::spawn(media, rx, hwnd.0 as isize, WM_APP_MEDIA);
        add_tray(hwnd);
        clip::listen(hwnd);
        dnd::register(hwnd, WM_APP_DROP, a.drops.clone());
        if a.s.phone_token.is_empty() { a.s.phone_token = phone::random_hex(); a.save(); }
        a.phone.token = a.s.phone_token.clone();
        if a.s.phone { a.phone.start(hwnd, WM_APP_PHONE, a.media_tx.clone()); }
        a.apply_dock();
        a.apply_glass();
        a.apply_widgets();
        a.apply_notifs();
        if a.s.wall_kind == 1 && std::path::Path::new(&a.s.wall_path).exists() || a.s.wall_kind == 2 { let (k, p) = (a.s.wall_kind, a.s.wall_path.clone()); a.start_wallpaper(k, p); }
        SetTimer(hwnd, ID_WIDGETS, 1000, None);
        a.sync_phone();
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        a.render();
        a.fetch_weather();
        SetTimer(hwnd, ID_TICK, 1000, None);
        SetTimer(hwnd, ID_WEATHER, 20 * 60 * 1000, None);

        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        #[allow(static_mut_refs)]
        { APP = None; }
        windows::Win32::System::Ole::OleUninitialize();
    }
    Ok(())
}
