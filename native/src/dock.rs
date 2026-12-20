//! The dock: a bar along the bottom of the screen that takes the place of the Windows taskbar.
//! Start button, pinned apps, open windows grouped by app with live (DWM) previews, folder stacks, Recycle Bin.
//! Windows tells us when windows change (WinEvent hooks), so nothing is polled while the PC is idle.
use crate::data::Pin;
use crate::gfx::{Align, Gfx, C, R};
use crate::Settings;
use std::collections::HashMap;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::FileSystem::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Threading::*;
use windows::Win32::UI::Accessibility::*;
use windows::Win32::UI::Controls::IImageList;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const WM_APP_DOCKSCAN: u32 = WM_APP + 10;
pub const WM_APP_APPBAR: u32 = WM_APP + 11;
pub const WM_APP_DOCKDROP: u32 = WM_APP + 12;
pub const ID_SCAN: usize = 20;
pub const ID_POLL: usize = 21;
pub const ID_HOVER: usize = 22;
pub const ID_POPCLOSE: usize = 23;

const MAG: f32 = 0.32;
const BAR_BG: C = C(0x0e0e12, 0.90);
const CARD2: C = C::rgb(0x1c1c21);
const TEXT: C = C::rgb(0xf2f2f4);
const MUTED: C = C::rgb(0x9a9aa4);
const COLORS: [u32; 6] = [0xff7a59, 0x4ade80, 0x38bdf8, 0xa78bfa, 0xf472b6, 0xfacc15];

#[derive(Clone)]
pub struct Win { pub h: isize, pub title: String, pub exe: String, pub min: bool }

#[derive(Clone, PartialEq, Debug)]
pub enum Kind { Start, Pin(u64), Run(String), Bin, Sep }

#[derive(Clone)]
pub struct Item { pub kind: Kind, pub name: String, pub icon: Option<String>, pub pin_kind: u8, pub wins: Vec<Win> }

#[derive(Clone, PartialEq)]
enum Pop { None, Previews(Kind), Stack(u64) }

#[derive(Clone, Copy, PartialEq)]
enum PAct { Activate(isize), Close(isize), Open(usize), OpenFolder }

/// What the dock asks the app to change in its saved data.
pub enum DockAct { PinPaths(Vec<String>), PinExe(String, String), Unpin(u64), Move(u64, usize), OpenSettings }

static mut DOCK_HWND: isize = 0;

pub struct Dock {
    pub hwnd: HWND,
    pub popup: HWND,
    g: Gfx,
    pg: Gfx,
    scale: f32,
    mon: RECT,
    wins: Vec<Win>,
    fg: isize,
    items: Vec<Item>,
    rects: Vec<R>,
    icons: HashMap<String, Option<ID2D1Bitmap>>,
    picons: HashMap<String, Option<ID2D1Bitmap>>,
    names: HashMap<String, String>,
    lnk: HashMap<String, String>,
    hover: Option<usize>,
    mouse: (f32, f32),
    inside: bool,
    tracking: bool,
    press: Option<(usize, f32)>,
    drag: Option<(u64, f32)>,
    pop: Pop,
    pop_anchor: f32,
    pop_hits: Vec<(R, PAct)>,
    pop_hover: Option<PAct>,
    pop_inside: bool,
    pop_tracking: bool,
    pop_files: Vec<(String, String, bool)>,
    thumbs: Vec<isize>,
    bin_full: bool,
    win_w: f32,
    win_h: f32,
    bar: R,
    appbar: bool,
    appbar_h: i32,
    thumb_for: Vec<isize>,
    glass: bool,
    shapes: Vec<crate::sys::Shape>,
    hooks: Vec<HWINEVENTHOOK>,
    pub drops: std::sync::Arc<std::sync::Mutex<Vec<crate::dnd::DropEvent>>>,
}

fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() }

// ============================================================ windows
unsafe extern "system" fn enum_cb(h: HWND, l: LPARAM) -> BOOL {
    let out = &mut *(l.0 as *mut Vec<HWND>);
    out.push(h);
    TRUE
}

fn exe_of(pid: u32) -> String {
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return String::new() };
        let mut buf = [0u16; 1024];
        let mut n = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut n).is_ok();
        let _ = CloseHandle(h);
        if ok { String::from_utf16_lossy(&buf[..n as usize]) } else { String::new() }
    }
}

/// Top-level app windows, the way the taskbar would list them.
pub fn list_windows(own_pid: u32) -> (Vec<Win>, isize) {
    let mut hs: Vec<HWND> = Vec::new();
    unsafe { let _ = EnumWindows(Some(enum_cb), LPARAM(&mut hs as *mut _ as isize)); }
    let mut out = Vec::new();
    let mut pid_exe: HashMap<u32, String> = HashMap::new();
    for h in hs {
        unsafe {
            if !IsWindowVisible(h).as_bool() { continue; }
            if GetWindow(h, GW_OWNER).map(|o| !o.0.is_null()).unwrap_or(false) { continue; }
            let ex = GetWindowLongW(h, GWL_EXSTYLE) as u32;
            if ex & WS_EX_TOOLWINDOW.0 != 0 && ex & WS_EX_APPWINDOW.0 == 0 { continue; }
            if ex & WS_EX_NOACTIVATE.0 != 0 && ex & WS_EX_APPWINDOW.0 == 0 { continue; }
            let mut cloaked: u32 = 0;
            if DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut u32 as *mut _, 4).is_ok() && cloaked != 0 { continue; }
            let len = GetWindowTextLengthW(h);
            if len == 0 { continue; }
            let mut cls = [0u16; 64];
            let n = GetClassNameW(h, &mut cls) as usize;
            let c = String::from_utf16_lossy(&cls[..n]);
            if matches!(c.as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd" | "AsmoNotch" | "AsmoDock" | "AsmoDockPopup") { continue; }
            let mut pid = 0u32;
            GetWindowThreadProcessId(h, Some(&mut pid));
            if pid == own_pid { continue; }
            let mut t = vec![0u16; len as usize + 1];
            let tn = GetWindowTextW(h, &mut t) as usize;
            let exe = pid_exe.entry(pid).or_insert_with(|| exe_of(pid)).clone();
            out.push(Win { h: h.0 as isize, title: String::from_utf16_lossy(&t[..tn]), exe, min: IsIconic(h).as_bool() });
        }
    }
    let fg = unsafe { GetForegroundWindow().0 as isize };
    (out, fg)
}

pub fn activate(h: isize) {
    unsafe {
        let w = HWND(h as _);
        if IsIconic(w).as_bool() { let _ = ShowWindow(w, SW_RESTORE); }
        // a quick Alt tap lets the dock hand the foreground to another window
        keybd_event(VK_MENU.0 as u8, 0, KEYBD_EVENT_FLAGS(0), 0);
        let _ = SetForegroundWindow(w);
        keybd_event(VK_MENU.0 as u8, 0, KEYEVENTF_KEYUP, 0);
    }
}
fn minimize(h: isize) { unsafe { let _ = ShowWindow(HWND(h as _), SW_MINIMIZE); } }
fn close_win(h: isize) { unsafe { let _ = PostMessageW(HWND(h as _), WM_CLOSE, WPARAM(0), LPARAM(0)); } }
fn keys(vks: &[VIRTUAL_KEY]) {
    unsafe {
        for k in vks { keybd_event(k.0 as u8, 0, KEYBD_EVENT_FLAGS(0), 0); }
        for k in vks.iter().rev() { keybd_event(k.0 as u8, 0, KEYEVENTF_KEYUP, 0); }
    }
}

// ============================================================ names, icons, shortcuts
/// "Google Chrome" rather than "chrome": the program's own description, if it has one.
fn describe(exe: &str) -> String {
    let fallback = || {
        let stem = std::path::Path::new(exe).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        let mut c = stem.chars();
        match c.next() { Some(f) => f.to_uppercase().collect::<String>() + c.as_str(), None => stem }
    };
    let w = wide(exe);
    unsafe {
        let size = GetFileVersionInfoSizeW(PCWSTR(w.as_ptr()), None);
        if size == 0 { return fallback(); }
        let mut buf = vec![0u8; size as usize];
        if GetFileVersionInfoW(PCWSTR(w.as_ptr()), 0, size, buf.as_mut_ptr() as *mut _).is_err() { return fallback(); }
        let mut p: *mut core::ffi::c_void = std::ptr::null_mut();
        let mut n = 0u32;
        let mut lang = String::from("040904b0");
        if VerQueryValueW(buf.as_ptr() as *const _, w!("\\VarFileInfo\\Translation"), &mut p, &mut n).as_bool() && n >= 4 {
            let t = std::slice::from_raw_parts(p as *const u16, 2);
            lang = format!("{:04x}{:04x}", t[0], t[1]);
        }
        let q = wide(&format!("\\StringFileInfo\\{}\\FileDescription", lang));
        if VerQueryValueW(buf.as_ptr() as *const _, PCWSTR(q.as_ptr()), &mut p, &mut n).as_bool() && n > 1 {
            let s = String::from_utf16_lossy(std::slice::from_raw_parts(p as *const u16, n as usize - 1)).trim().to_string();
            if !s.is_empty() && s.len() < 60 { return s; }
        }
    }
    fallback()
}

/// The 48 px shell icon for a file, folder or program.
fn big_icon(path: &str) -> Option<HICON> {
    let w = wide(path);
    let mut info = SHFILEINFOW::default();
    unsafe {
        let r = SHGetFileInfoW(PCWSTR(w.as_ptr()), FILE_FLAGS_AND_ATTRIBUTES(0), Some(&mut info), std::mem::size_of::<SHFILEINFOW>() as u32, SHGFI_SYSICONINDEX);
        if r == 0 { return None; }
        let list: IImageList = SHGetImageList(SHIL_EXTRALARGE as i32).ok()?;
        list.GetIcon(info.iIcon, 0x1 /* ILD_TRANSPARENT */).ok()
    }
}

/// Where a .lnk shortcut points.
fn shortcut_target(path: &str) -> Option<String> {
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let pf: IPersistFile = link.cast().ok()?;
        let w = wide(path);
        pf.Load(PCWSTR(w.as_ptr()), STGM_READ).ok()?;
        let mut buf = [0u16; 1024];
        link.GetPath(&mut buf, std::ptr::null_mut(), 0).ok()?;
        let n = buf.iter().position(|c| *c == 0).unwrap_or(0);
        if n == 0 { None } else { Some(String::from_utf16_lossy(&buf[..n])) }
    }
}

pub fn default_pins(next_id: &mut u64) -> Vec<Pin> {
    let mut pins = Vec::new();
    let mut add = |kind: u8, path: String, name: &str| { *next_id += 1; pins.push(Pin { id: *next_id, kind, path, name: name.to_string() }); };
    let env = |k: &str| std::env::var(k).unwrap_or_default();
    let root = { let r = env("SystemRoot"); if r.is_empty() { "C:\\Windows".to_string() } else { r } };
    add(0, format!("{}\\explorer.exe", root), "File Explorer");
    let find = |rel: &str| -> Option<String> {
        for b in [env("ProgramFiles(x86)"), env("ProgramFiles"), env("LOCALAPPDATA")] {
            if b.is_empty() { continue; }
            let p = format!("{}\\{}", b, rel);
            if std::path::Path::new(&p).exists() { return Some(p); }
        }
        None
    };
    if let Some(p) = find("Microsoft\\Edge\\Application\\msedge.exe") { add(0, p, "Microsoft Edge"); }
    if let Some(p) = find("Google\\Chrome\\Application\\chrome.exe") { add(0, p, "Google Chrome"); }
    let spotify = format!("{}\\Spotify\\Spotify.exe", env("APPDATA"));
    if std::path::Path::new(&spotify).exists() { add(0, spotify, "Spotify"); }
    add(2, "ms-settings:".into(), "Settings");
    let downloads = crate::phone::received_dir().parent().map(|p| p.display().to_string()).unwrap_or_default();
    if !downloads.is_empty() { add(1, downloads, "Downloads"); }
    let docs = format!("{}\\Documents", env("USERPROFILE"));
    if std::path::Path::new(&docs).exists() { add(1, docs, "Documents"); }
    pins
}

// ============================================================ the taskbar and screen space
fn tray_bar() -> APPBARDATA {
    APPBARDATA { cbSize: std::mem::size_of::<APPBARDATA>() as u32, hWnd: unsafe { FindWindowW(w!("Shell_TrayWnd"), PCWSTR::null()).unwrap_or_default() }, ..Default::default() }
}
pub fn taskbar_state() -> u32 { let mut d = tray_bar(); unsafe { SHAppBarMessage(ABM_GETSTATE, &mut d) as u32 } }
pub fn set_taskbar_state(state: u32) { let mut d = tray_bar(); d.lParam = LPARAM(state as isize); unsafe { SHAppBarMessage(ABM_SETSTATE, &mut d); } }
pub const ABS_AUTOHIDE: u32 = 1;

impl Dock {
    pub fn new(inst: HINSTANCE) -> Result<Dock> {
        unsafe {
            let wc = WNDCLASSW { lpfnWndProc: Some(crate::dock_proc), hInstance: inst, lpszClassName: w!("AsmoDock"), hCursor: LoadCursorW(None, IDC_ARROW)?, ..Default::default() };
            RegisterClassW(&wc);
            let pc = WNDCLASSW { lpfnWndProc: Some(crate::popup_proc), hInstance: inst, lpszClassName: w!("AsmoDockPopup"), hCursor: LoadCursorW(None, IDC_ARROW)?, hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0), ..Default::default() };
            RegisterClassW(&pc);
            let hwnd = CreateWindowExW(WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, w!("AsmoDock"), w!("Asmo Dock"), WS_POPUP, 0, 0, 10, 10, None, None, inst, None)?;
            let popup = CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, w!("AsmoDockPopup"), w!("Asmo"), WS_POPUP, 0, 0, 10, 10, None, None, inst, None)?;
            // rounded corners on Windows 11 (ignored on 10)
            let round: u32 = 2;
            let _ = DwmSetWindowAttribute(popup, DWMWA_WINDOW_CORNER_PREFERENCE, &round as *const u32 as *const _, 4);
            DOCK_HWND = hwnd.0 as isize;
            let mut hooks = Vec::new();
            for (a, b) in [(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND), (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND), (EVENT_OBJECT_DESTROY, EVENT_OBJECT_HIDE), (EVENT_OBJECT_NAMECHANGE, EVENT_OBJECT_NAMECHANGE)] {
                let h = SetWinEventHook(a, b, None, Some(win_event), 0, 0, WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS);
                if !h.is_invalid() { hooks.push(h); }
            }
            let drops = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
            crate::dnd::register(hwnd, WM_APP_DOCKDROP, drops.clone());
            let mut d = Dock {
                hwnd, popup, g: Gfx::new()?, pg: Gfx::new()?, scale: 1.0, mon: RECT::default(), wins: Vec::new(), fg: 0, items: Vec::new(), rects: Vec::new(),
                icons: HashMap::new(), picons: HashMap::new(), names: HashMap::new(), lnk: HashMap::new(), hover: None, mouse: (0.0, 0.0), inside: false, tracking: false,
                press: None, drag: None, pop: Pop::None, pop_anchor: 0.0, pop_hits: Vec::new(), pop_hover: None, pop_inside: false, pop_tracking: false, pop_files: Vec::new(),
                thumbs: Vec::new(), bin_full: false, win_w: 0.0, win_h: 0.0, bar: R::new(0.0, 0.0, 0.0, 0.0), appbar: false, appbar_h: 0, thumb_for: Vec::new(), glass: false, shapes: Vec::new(), hooks, drops,
            };
            d.place();
            d.scan(true);
            SetTimer(hwnd, ID_POLL, 4000, None);
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            Ok(d)
        }
    }

    pub fn set_glass(&mut self, on: bool) {
        self.glass = on;
        crate::sys::set_blur(self.hwnd, on);
        crate::sys::set_blur(self.popup, on);
        crate::sys::see_through(self.popup, on);
        if !on { crate::sys::set_shapes(self.hwnd, &[]); }
        self.shapes.clear();
        if self.pop != Pop::None { self.hide_popup(); }
    }

    pub fn destroy(&mut self) {
        unsafe {
            self.hide_popup();
            for h in self.hooks.drain(..) { let _ = UnhookWinEvent(h); }
            self.remove_appbar();
            let _ = windows::Win32::System::Ole::RevokeDragDrop(self.hwnd);
            let _ = DestroyWindow(self.popup);
            let _ = DestroyWindow(self.hwnd);
            DOCK_HWND = 0;
        }
    }

    pub fn place(&mut self) {
        unsafe {
            let mon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
            let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
            let _ = GetMonitorInfoW(mon, &mut mi);
            self.mon = mi.rcMonitor;
            let (mut dx, mut dy) = (96u32, 96u32);
            let _ = windows::Win32::UI::HiDpi::GetDpiForMonitor(mon, windows::Win32::UI::HiDpi::MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
            self.scale = dx as f32 / 96.0;
        }
    }

    /// Re-read the open windows (called when Windows reports a change, and every few seconds as a fallback).
    pub fn scan(&mut self, check_bin: bool) -> bool {
        let (w, fg) = list_windows(std::process::id());
        let sig = |v: &Vec<Win>| v.iter().map(|x| format!("{}{}{}", x.h, x.title, x.min)).collect::<String>();
        let changed = sig(&w) != sig(&self.wins) || fg != self.fg;
        self.wins = w; self.fg = fg;
        if !check_bin { return changed; }
        let full = unsafe {
            let mut q = SHQUERYRBINFO { cbSize: std::mem::size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
            SHQueryRecycleBinW(PCWSTR::null(), &mut q).is_ok() && q.i64NumItems > 0
        };
        let ch = changed || full != self.bin_full;
        self.bin_full = full;
        ch
    }

    fn group_key(w: &Win) -> String {
        let e = w.exe.to_lowercase();
        if e.is_empty() || e.ends_with("\\applicationframehost.exe") { format!("title:{}", w.title) } else { e }
    }
    fn pin_target(&mut self, p: &Pin) -> Option<String> {
        if p.kind != 0 { return None; }
        if p.path.to_lowercase().ends_with(".lnk") {
            if let Some(t) = self.lnk.get(&p.path) { return Some(t.clone()); }
            let t = shortcut_target(&p.path).unwrap_or_else(|| p.path.clone()).to_lowercase();
            self.lnk.insert(p.path.clone(), t.clone());
            return Some(t);
        }
        Some(p.path.to_lowercase())
    }
    fn name_for(&mut self, w: &Win) -> String {
        if w.exe.is_empty() || w.exe.to_lowercase().ends_with("applicationframehost.exe") { return w.title.rsplit(" - ").next().unwrap_or(&w.title).to_string(); }
        if let Some(n) = self.names.get(&w.exe) { return n.clone(); }
        let n = describe(&w.exe);
        self.names.insert(w.exe.clone(), n.clone());
        n
    }

    fn build(&mut self, pins: &[Pin]) {
        let mut groups: Vec<(String, Vec<Win>)> = Vec::new();
        for w in &self.wins {
            let k = Self::group_key(w);
            match groups.iter_mut().find(|g| g.0 == k) { Some(g) => g.1.push(w.clone()), None => groups.push((k, vec![w.clone()])) }
        }
        let mut items = vec![Item { kind: Kind::Start, name: "Start".into(), icon: None, pin_kind: 0, wins: vec![] }, Item { kind: Kind::Sep, name: String::new(), icon: None, pin_kind: 0, wins: vec![] }];
        let mut used = std::collections::HashSet::new();
        for p in pins {
            let t = self.pin_target(p);
            let wins = t.as_ref().and_then(|t| groups.iter().find(|g| &g.0 == t)).map(|g| g.1.clone()).unwrap_or_default();
            if let Some(t) = t { used.insert(t); }
            items.push(Item { kind: Kind::Pin(p.id), name: p.name.clone(), icon: if p.kind == 2 { None } else { Some(p.path.clone()) }, pin_kind: p.kind, wins });
        }
        let mut running = Vec::new();
        for (k, ws) in &groups {
            if used.contains(k) { continue; }
            let name = self.name_for(&ws[0]);
            let icon = if ws[0].exe.is_empty() || k.starts_with("title:") { None } else { Some(ws[0].exe.clone()) };
            running.push(Item { kind: Kind::Run(k.clone()), name, icon, pin_kind: 0, wins: ws.clone() });
        }
        if !running.is_empty() { items.push(Item { kind: Kind::Sep, name: String::new(), icon: None, pin_kind: 0, wins: vec![] }); items.extend(running); }
        items.push(Item { kind: Kind::Sep, name: String::new(), icon: None, pin_kind: 0, wins: vec![] });
        items.push(Item { kind: Kind::Bin, name: "Recycle Bin".into(), icon: None, pin_kind: 0, wins: vec![] });
        self.items = items;
    }

    fn icon_bmp(&mut self, path: &str) -> Option<ID2D1Bitmap> {
        if let Some(b) = self.icons.get(path) { return b.clone(); }
        let b = big_icon(path).and_then(|h| { let b = self.g.icon_bitmap(h); unsafe { let _ = DestroyIcon(h); } b });
        if self.icons.len() > 300 { self.icons.clear(); }
        self.icons.insert(path.to_string(), b.clone());
        b
    }
    fn picon_bmp(&mut self, path: &str) -> Option<ID2D1Bitmap> {
        if let Some(b) = self.picons.get(path) { return b.clone(); }
        let b = big_icon(path).and_then(|h| { let b = self.pg.icon_bitmap(h); unsafe { let _ = DestroyIcon(h); } b });
        if self.picons.len() > 300 { self.picons.clear(); }
        self.picons.insert(path.to_string(), b.clone());
        b
    }

    // ============================================================ layout + drawing
    fn base_widths(&self, s: f32) -> Vec<f32> { self.items.iter().map(|i| if i.kind == Kind::Sep { 13.0 } else { s }).collect() }

    pub fn render(&mut self, set: &Settings, pins: &[Pin], accent: u32) {
        self.build(pins);
        let s = set.dock_size.clamp(32, 80) as f32;
        let gap = 6.0;
        let pad = 10.0;
        let base = self.base_widths(s);
        let bar_w: f32 = base.iter().sum::<f32>() + gap * (base.len() as f32 - 1.0) + pad * 2.0;
        let bar_h = s + 14.0;
        let grow = if set.dock_magnify { s * MAG } else { 0.0 };
        let tip_h = 40.0;
        self.win_w = (bar_w + s * 3.0).max(560.0);
        self.win_h = bar_h + 8.0 + grow + tip_h;
        let bx = (self.win_w - bar_w) / 2.0;
        // magnify: scale tiles near the mouse, keep the bar centred
        let mut scales = vec![1.0f32; base.len()];
        if self.inside && set.dock_magnify && self.drag.is_none() {
            let mut x = bx + pad;
            for (i, w) in base.iter().enumerate() {
                if self.items[i].kind != Kind::Sep {
                    let d = (self.mouse.0 - (x + w / 2.0)).abs() / s;
                    scales[i] = 1.0 + MAG * (1.0 - d / 2.2).max(0.0).powi(2);
                }
                x += w + gap;
            }
        }
        let widths: Vec<f32> = base.iter().zip(&scales).map(|(w, k)| w * k).collect();
        let full_w: f32 = widths.iter().sum::<f32>() + gap * (widths.len() as f32 - 1.0) + pad * 2.0;
        let bar = R::new((self.win_w - full_w) / 2.0, self.win_h - 8.0 - bar_h, full_w, bar_h);
        self.bar = bar;
        let mut rects = Vec::new();
        let mut x = bar.x + pad;
        for (i, w) in widths.iter().enumerate() {
            let h = if self.items[i].kind == Kind::Sep { s } else { s * scales[i] };
            rects.push(R::new(x, bar.bottom() - 7.0 - h, *w, h));
            x += w + gap;
        }
        self.rects = rects;

        unsafe {
            if self.g.resize(self.win_w, self.win_h, self.scale).is_err() { return; }
            self.g.begin();
            self.g.translate(0.0, 0.0);
            let ac = C::rgb(accent);
            let rad = s * 0.42 + 7.0;
            if self.glass {
                self.g.rrect(bar, rad, C(0x0b0b10, crate::ui::glass_alpha()));
                self.g.rrect_grad(bar, rad, &crate::ui::SHEEN);
                self.g.rrect_line(bar.inset(0.5), rad, C(0xffffff, 0.16), 1.0);
            } else {
                self.g.rrect(bar, rad, BAR_BG);
                self.g.rrect_line(bar, rad, C(0xffffff, 0.08), 1.0);
            }
            // where a dragged pin would land
            let drop_at = self.drag.map(|(_, mx)| self.drop_index(mx, pins));
            let items = self.items.clone();
            let mut pin_i = 0usize;
            for (i, it) in items.iter().enumerate() {
                let r = self.rects[i];
                if it.kind == Kind::Sep { self.g.rect(R::new(r.cx() - 0.5, bar.y + 12.0, 1.0, bar.h - 24.0), C(0xffffff, 0.14)); continue; }
                if let Kind::Pin(id) = it.kind {
                    if drop_at == Some(pin_i) { self.g.rrect(R::new(r.x - 5.0, r.y + r.h * 0.1, 3.0, r.h * 0.8), 1.5, ac); }
                    pin_i += 1;
                    if self.drag.map(|d| d.0) == Some(id) { self.g.alpha = 0.3; }
                }
                if self.glass && r.y < bar.y - 0.5 { self.g.rrect(r, r.w * 0.26, C(0x0b0b10, crate::ui::glass_alpha())); }
                let active = it.wins.iter().any(|w| w.h == self.fg && !w.min);
                if self.hover == Some(i) || active { self.g.rrect(r, r.w * 0.26, C(0xffffff, if active { 0.11 } else { 0.07 })); }
                let ir = R::new(r.x + r.w * 0.14, r.y + r.h * 0.14, r.w * 0.72, r.h * 0.72);
                match &it.kind {
                    Kind::Start => crate::ui::icon_g(&self.g, "start", ir.x + ir.w * 0.1, ir.y + ir.h * 0.1, ir.w * 0.8, ac),
                    Kind::Bin => crate::ui::icon_g(&self.g, if self.bin_full { "binfull" } else { "bin" }, ir.x + ir.w * 0.12, ir.y + ir.h * 0.12, ir.w * 0.76, C::rgb(0xd6d6dc)),
                    _ if it.pin_kind == 2 => { self.g.rrect(ir, ir.w * 0.24, C::rgb(0x2a2a31)); crate::ui::icon_g(&self.g, "gear", ir.x + ir.w * 0.2, ir.y + ir.h * 0.2, ir.w * 0.6, TEXT); }
                    _ => {
                        let bmp = it.icon.clone().and_then(|p| self.icon_bmp(&p));
                        match bmp {
                            Some(b) => self.g.bitmap(&b, ir, 0.0),
                            None => {
                                let col = COLORS[it.name.bytes().map(|b| b as usize).sum::<usize>() % COLORS.len()];
                                self.g.rrect(ir, ir.w * 0.24, C::rgb(col));
                                let l: String = it.name.chars().next().map(|c| c.to_uppercase().collect()).unwrap_or_default();
                                self.g.text(&l, ir, ir.h * 0.5, 700, C::rgb(0x111111), Align::Center);
                            }
                        }
                    }
                }
                self.g.alpha = 1.0;
                // open-window dots
                let n = it.wins.len().min(3);
                if n > 0 {
                    let dy = bar.bottom() - 4.0;
                    if active { self.g.rrect(R::new(r.cx() - 6.0, dy - 2.0, 12.0, 4.0), 2.0, ac); }
                    else { for k in 0..n { let dx = r.cx() + (k as f32 - (n as f32 - 1.0) / 2.0) * 7.0; self.g.circle(dx, dy, 2.3, C::rgb(0x9a9aa4)); } }
                }
            }
            // dragged pin follows the mouse
            if let Some((id, mx)) = self.drag {
                if let Some(it) = items.iter().find(|i| i.kind == Kind::Pin(id)) {
                    let r = R::new(mx - s / 2.0, bar.y + 7.0 - 10.0, s, s);
                    match it.icon.clone().and_then(|p| self.icon_bmp(&p)) { Some(b) => self.g.bitmap(&b, r.inset(s * 0.14), 0.0), None => self.g.rrect(r.inset(s * 0.14), s * 0.17, CARD2) }
                }
            }
            // tooltip
            let mut tip_rect: Option<R> = None;
            if let (Some(i), Pop::None, None) = (self.hover, &self.pop, self.drag) {
                if let Some(it) = items.get(i) {
                    let label = if it.wins.len() == 1 { it.wins[0].title.clone() } else { it.name.clone() };
                    if !label.is_empty() {
                        let tw = (self.g.measure(&label, 12.0, 400) + 22.0).min(360.0);
                        let r = self.rects[i];
                        let tr = R::new((r.cx() - tw / 2.0).clamp(4.0, self.win_w - tw - 4.0), r.y - 34.0, tw, 26.0);
                        self.g.rrect(tr, 8.0, if self.glass { C(0x0b0b10, crate::ui::glass_alpha().max(0.5)) } else { C(0x141418, 0.96) });
                        tip_rect = Some(tr);
                        self.g.text(&label, R::new(tr.x + 10.0, tr.y, tr.w - 20.0, tr.h), 12.0, 400, TEXT, Align::Center);
                    }
                }
            }
            let _ = self.g.end();
            // glass: cut the window (and its blur) to the bar, the tooltip and any raised icons
            if self.glass {
                let k = self.scale;
                let sh_of = |r: R, rad: f32| crate::sys::Shape { l: (r.x * k).floor() as i32, t: (r.y * k).floor() as i32, r: (r.right() * k).ceil() as i32, b: (r.bottom() * k).ceil() as i32, rad: (rad * k).round() as i32, top_round: true };
                let mut sh = vec![sh_of(bar, rad)];
                if let Some(tr) = tip_rect { sh.push(sh_of(tr, 8.0)); }
                for (i, r) in self.rects.iter().enumerate() { if self.items[i].kind != Kind::Sep && r.y < bar.y - 0.5 { sh.push(sh_of(*r, r.w * 0.26)); } }
                if self.drag.is_some() { sh.push(sh_of(R::new(0.0, bar.y - s * 0.5, self.win_w, s * 0.5 + 1.0), 0.0)); }
                if sh != self.shapes { crate::sys::set_shapes(self.hwnd, &sh); self.shapes = sh; }
            }
            let x = self.mon.left + ((self.mon.right - self.mon.left) as f32 - self.win_w * self.scale) as i32 / 2;
            let y = self.mon.bottom - (self.win_h * self.scale).round() as i32;
            self.g.present(self.hwnd, x, y);
        }
        if set.dock_reserve { self.update_appbar(bar_h + 8.0 + 6.0); } else { self.remove_appbar(); }
    }

    // ============================================================ reserve screen space (maximized windows stop above the dock)
    fn update_appbar(&mut self, h_dip: f32) {
        let hp = (h_dip * self.scale).round() as i32;
        if self.appbar && hp == self.appbar_h { return; }
        self.appbar_h = hp;
        unsafe {
            let mut d = APPBARDATA { cbSize: std::mem::size_of::<APPBARDATA>() as u32, hWnd: self.hwnd, uCallbackMessage: WM_APP_APPBAR, uEdge: ABE_BOTTOM, ..Default::default() };
            if !self.appbar { SHAppBarMessage(ABM_NEW, &mut d); self.appbar = true; }
            d.rc = RECT { left: self.mon.left, right: self.mon.right, bottom: self.mon.bottom, top: self.mon.bottom - (h_dip * self.scale).round() as i32 };
            SHAppBarMessage(ABM_QUERYPOS, &mut d);
            d.rc.top = d.rc.bottom - (h_dip * self.scale).round() as i32;
            SHAppBarMessage(ABM_SETPOS, &mut d);
        }
    }
    pub fn appbar_changed(&mut self) { self.appbar_h = 0; }
    pub fn remove_appbar(&mut self) {
        if !self.appbar { return; }
        unsafe { let mut d = APPBARDATA { cbSize: std::mem::size_of::<APPBARDATA>() as u32, hWnd: self.hwnd, ..Default::default() }; SHAppBarMessage(ABM_REMOVE, &mut d); }
        self.appbar = false;
        self.appbar_h = 0;
    }

    // ============================================================ mouse on the bar
    fn at(&self, x: f32, y: f32) -> Option<usize> {
        if !self.bar.contains(x, y) && !(y < self.bar.y && y > self.bar.y - self.bar.h * MAG && x > self.bar.x && x < self.bar.right()) { return None; }
        self.rects.iter().enumerate().find(|(i, r)| self.items[*i].kind != Kind::Sep && x >= r.x - 3.0 && x <= r.right() + 3.0).map(|(i, _)| i)
    }
    fn dip(&self, l: LPARAM) -> (f32, f32) { ((l.0 & 0xffff) as i16 as f32 / self.scale, ((l.0 >> 16) & 0xffff) as i16 as f32 / self.scale) }
    fn drop_index(&self, mx: f32, pins: &[Pin]) -> usize {
        let mut idx = 0;
        for (i, it) in self.items.iter().enumerate() {
            if let Kind::Pin(_) = it.kind { if mx > self.rects[i].cx() { idx += 1; } }
        }
        idx.min(pins.len())
    }

    /// Returns true if the dock needs drawing again.
    pub fn mouse_move(&mut self, l: LPARAM) -> bool {
        let (x, y) = self.dip(l);
        if !self.tracking {
            let mut t = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.hwnd, dwHoverTime: 0 };
            unsafe { let _ = TrackMouseEvent(&mut t); }
            self.tracking = true;
        }
        self.mouse = (x, y);
        self.inside = true;
        unsafe { let _ = KillTimer(self.hwnd, ID_POPCLOSE); }
        if let Some((i, x0)) = self.press {
            if (x - x0).abs() > 8.0 {
                if let Kind::Pin(id) = self.items[i].kind { self.drag = Some((id, x)); self.press = None; self.hide_popup(); unsafe { SetCapture(self.hwnd); } }
            }
        }
        if let Some((id, _)) = self.drag { self.drag = Some((id, x)); return true; }
        let h = self.at(x, y);
        if h != self.hover {
            self.hover = h;
            unsafe { let _ = KillTimer(self.hwnd, ID_HOVER); }
            if let Some(i) = h {
                // move previews to the new app, or open them after a short hover
                if !self.items[i].wins.is_empty() {
                    if matches!(self.pop, Pop::Previews(_)) { self.show_previews(i); } else { unsafe { SetTimer(self.hwnd, ID_HOVER, 500, None); } }
                } else if matches!(self.pop, Pop::Previews(_)) { self.hide_popup(); }
            }
        }
        true
    }
    pub fn mouse_leave(&mut self) {
        self.tracking = false; self.inside = false; self.hover = None;
        unsafe { let _ = KillTimer(self.hwnd, ID_HOVER); }
        if self.pop != Pop::None { unsafe { SetTimer(self.hwnd, ID_POPCLOSE, 400, None); } }
    }
    pub fn hover_timer(&mut self) {
        unsafe { let _ = KillTimer(self.hwnd, ID_HOVER); }
        if let Some(i) = self.hover { if !self.items[i].wins.is_empty() { self.show_previews(i); } }
    }
    pub fn button_down(&mut self, l: LPARAM) {
        let (x, y) = self.dip(l);
        self.press = self.at(x, y).map(|i| (i, x));
    }

    /// Left click. Returns what the app should change, if anything.
    pub fn button_up(&mut self, l: LPARAM, pins: &[Pin]) -> Option<DockAct> {
        let (x, y) = self.dip(l);
        unsafe { let _ = ReleaseCapture(); }
        if let Some((id, mx)) = self.drag.take() {
            return Some(DockAct::Move(id, self.drop_index(mx, pins)));
        }
        let pressed = self.press.take().map(|p| p.0);
        let i = self.at(x, y)?;
        if pressed != Some(i) { return None; }
        let it = self.items[i].clone();
        match &it.kind {
            Kind::Start => { self.hide_popup(); keys(&[VK_LWIN]); }
            Kind::Bin => { self.hide_popup(); crate::sys::open("shell:RecycleBinFolder"); }
            Kind::Pin(id) if it.pin_kind == 1 => {
                if self.pop == Pop::Stack(*id) { self.hide_popup(); } else { let p = pins.iter().find(|p| p.id == *id).cloned(); if let Some(p) = p { self.show_stack(i, &p); } }
            }
            _ => {
                if it.wins.len() == 1 {
                    self.hide_popup();
                    let w = &it.wins[0];
                    if w.h == self.fg && !w.min { minimize(w.h); } else { activate(w.h); }
                } else if it.wins.len() > 1 {
                    self.show_previews(i);
                } else if let Kind::Pin(id) = it.kind {
                    self.hide_popup();
                    if let Some(p) = pins.iter().find(|p| p.id == id) { crate::sys::open(&p.path); }
                }
            }
        }
        None
    }
    pub fn middle_click(&mut self, l: LPARAM, pins: &[Pin]) {
        let (x, y) = self.dip(l);
        let Some(i) = self.at(x, y) else { return };
        let it = &self.items[i];
        match &it.kind {
            Kind::Pin(id) => { if let Some(p) = pins.iter().find(|p| p.id == *id) { crate::sys::open(&p.path); } }
            Kind::Run(_) => { if let Some(w) = it.wins.first() { if !w.exe.is_empty() { crate::sys::open(&w.exe); } } }
            _ => {}
        }
    }

    /// Right-click menu.
    pub fn context_menu(&mut self, l: LPARAM, pins: &[Pin]) -> Option<DockAct> {
        let (x, y) = self.dip(l);
        let i = self.at(x, y)?;
        let it = self.items[i].clone();
        self.hide_popup();
        unsafe {
            let m = CreatePopupMenu().ok()?;
            let add = |id: usize, text: &str| { let t = wide(text); let _ = AppendMenuW(m, MF_STRING, id, PCWSTR(t.as_ptr())); };
            let sep = || { let _ = AppendMenuW(m, MF_SEPARATOR, 0, PCWSTR::null()); };
            let pin = match it.kind { Kind::Pin(id) => pins.iter().position(|p| p.id == id), _ => None };
            match &it.kind {
                Kind::Start => { add(1, "Show desktop"); add(2, "Task Manager"); add(3, "Windows Settings"); sep(); add(4, "Asmo settings…"); }
                Kind::Bin => { add(10, "Open Recycle Bin"); add(11, "Empty Recycle Bin…"); }
                _ => {
                    for (k, w) in it.wins.iter().take(10).enumerate() {
                        let t: String = if w.title.chars().count() > 50 { w.title.chars().take(50).collect::<String>() + "…" } else { w.title.clone() };
                        add(100 + k, &t);
                    }
                    if !it.wins.is_empty() { sep(); }
                    if let Some(pi) = pin {
                        add(20, if pins[pi].kind == 1 { "Open folder" } else if it.wins.is_empty() { "Open" } else { "New window" });
                        if pins[pi].kind != 2 { add(21, "Show in Explorer"); }
                        if pi > 0 { add(22, "Move left"); }
                        if pi + 1 < pins.len() { add(23, "Move right"); }
                        add(24, "Unpin from dock");
                    } else if let Some(w) = it.wins.first() {
                        add(20, "New window");
                        if !w.exe.is_empty() { add(25, "Pin to dock"); }
                    }
                    if !it.wins.is_empty() { add(26, if it.wins.len() > 1 { "Close all windows" } else { "Close window" }); }
                }
            }
            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let _ = SetForegroundWindow(self.hwnd);
            let cmd = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN | TPM_CENTERALIGN, pt.x, pt.y, 0, self.hwnd, None).0 as usize;
            let _ = PostMessageW(self.hwnd, WM_NULL, WPARAM(0), LPARAM(0));
            let _ = DestroyMenu(m);
            match cmd {
                1 => keys(&[VK_LWIN, VK_D]),
                2 => crate::sys::open("taskmgr.exe"),
                3 => crate::sys::open("ms-settings:"),
                4 => return Some(DockAct::OpenSettings),
                10 => crate::sys::open("shell:RecycleBinFolder"),
                11 => { let _ = SHEmptyRecycleBinW(self.hwnd, PCWSTR::null(), 0); self.bin_full = false; }
                20 => match pin { Some(pi) => crate::sys::open(&pins[pi].path), None => if let Some(w) = it.wins.first() { crate::sys::open(&w.exe) } },
                21 => if let Some(pi) = pin { crate::sys::reveal(&pins[pi].path) },
                22 => if let Some(pi) = pin { return Some(DockAct::Move(pins[pi].id, pi - 1)) },
                23 => if let Some(pi) = pin { return Some(DockAct::Move(pins[pi].id, pi + 2)) },
                24 => if let Some(pi) = pin { return Some(DockAct::Unpin(pins[pi].id)) },
                25 => if let Some(w) = it.wins.first() { return Some(DockAct::PinExe(w.exe.clone(), it.name.clone())) },
                26 => for w in &it.wins { close_win(w.h) },
                c if (100..110).contains(&c) => if let Some(w) = it.wins.get(c - 100) { activate(w.h) },
                _ => {}
            }
        }
        None
    }

    // ============================================================ popup: live previews and folder stacks
    fn show_previews(&mut self, i: usize) {
        let it = self.items[i].clone();
        self.pop = Pop::Previews(it.kind.clone());
        self.pop_anchor = self.rects[i].cx();
        self.draw_popup(Some(&it), None);
    }
    fn show_stack(&mut self, i: usize, pin: &Pin) {
        let mut files: Vec<(String, String, bool, std::time::SystemTime)> = std::fs::read_dir(&pin.path).map(|rd| rd.flatten().filter_map(|e| {
            let name = e.file_name().to_string_lossy().to_string();
            if name.starts_with('.') || name.eq_ignore_ascii_case("desktop.ini") { return None; }
            let md = e.metadata().ok()?;
            Some((e.path().display().to_string(), name, md.is_dir(), md.modified().unwrap_or(std::time::UNIX_EPOCH)))
        }).collect()).unwrap_or_default();
        files.sort_by(|a, b| b.3.cmp(&a.3));
        self.pop_files = files.into_iter().take(24).map(|f| (f.0, f.1, f.2)).collect();
        self.pop = Pop::Stack(pin.id);
        self.pop_anchor = self.rects[i].cx();
        let p = pin.clone();
        self.draw_popup(None, Some(&p));
    }
    pub fn hide_popup(&mut self) {
        self.clear_thumbs();
        self.thumb_for.clear();
        if self.pop != Pop::None { unsafe { let _ = ShowWindow(self.popup, SW_HIDE); } }
        self.pop = Pop::None; self.pop_hover = None; self.pop_inside = false;
    }
    fn clear_thumbs(&mut self) { for t in self.thumbs.drain(..) { unsafe { let _ = DwmUnregisterThumbnail(t); } } }

    fn draw_popup(&mut self, run: Option<&Item>, stack: Option<&Pin>) {
        let want: Vec<isize> = run.map(|it| it.wins.iter().take(6).map(|w| w.h).collect()).unwrap_or_default();
        let keep = !want.is_empty() && want == self.thumb_for && !self.thumbs.is_empty();
        if !keep { self.clear_thumbs(); }
        self.thumb_for = want;
        self.pop_hits.clear();
        let (w, h) = if let Some(it) = run { (it.wins.len().min(6) as f32 * 208.0 + 12.0, 168.0) }
            else { let rows = ((self.pop_files.len().max(1) + 3) / 4).min(5) as f32; (4.0 * 88.0 + 20.0, 44.0 + rows * 80.0 + 10.0) };
        unsafe {
            if self.pg.resize(w, h, self.scale).is_err() { return; }
            self.pg.begin();
            if self.glass {
                self.pg.rect(R::new(0.0, 0.0, w, h), C(0x0b0b10, crate::ui::glass_alpha().max(0.45)));
                self.pg.rrect_grad(R::new(0.0, 0.0, w, h), 8.0, &crate::ui::SHEEN);
            } else {
                self.pg.rect(R::new(0.0, 0.0, w, h), C::rgb(0x101014));
            }
            self.pg.rrect_line(R::new(0.5, 0.5, w - 1.0, h - 1.0), 8.0, C(0xffffff, 0.08), 1.0);
            let mut thumb_rects = Vec::new();
            if let Some(it) = run {
                let icon = it.icon.clone().and_then(|p| self.picon_bmp(&p));
                for (k, win) in it.wins.iter().take(6).enumerate() {
                    let card = R::new(6.0 + k as f32 * 208.0, 6.0, 202.0, 156.0);
                    let hov = self.pop_hover == Some(PAct::Activate(win.h));
                    self.pg.rrect(card, 12.0, C(0xffffff, if hov { 0.09 } else { 0.04 }));
                    if win.h == self.fg && !win.min { self.pg.rrect_line(card.inset(0.75), 11.5, C::rgb(0xff7a59), 1.5); }
                    if let Some(b) = &icon { self.pg.bitmap(b, R::new(card.x + 8.0, card.y + 8.0, 16.0, 16.0), 0.0); }
                    self.pg.text(&win.title, R::new(card.x + 30.0, card.y + 4.0, card.w - 60.0, 24.0), 12.0, 400, TEXT, Align::Left);
                    let x = R::new(card.right() - 26.0, card.y + 6.0, 20.0, 20.0);
                    if self.pop_hover == Some(PAct::Close(win.h)) { self.pg.rrect(x, 6.0, C::rgb(0xe5484d)); }
                    self.pg.text("✕", x, 11.0, 400, if self.pop_hover == Some(PAct::Close(win.h)) { TEXT } else { MUTED }, Align::Center);
                    let shot = R::new(card.x + 6.0, card.y + 32.0, card.w - 12.0, card.h - 38.0);
                    self.pg.rrect(shot, 8.0, C::rgb(0x08080a));
                    if win.min { self.pg.text("Minimized", shot, 12.0, 400, C::rgb(0x5a5a63), Align::Center); }
                    thumb_rects.push((win.h, shot));
                    self.pop_hits.push((card, PAct::Activate(win.h)));
                    self.pop_hits.push((x, PAct::Close(win.h)));
                }
            } else if let Some(p) = stack {
                self.pg.text(&p.name.to_uppercase(), R::new(14.0, 8.0, w - 160.0, 26.0), 11.0, 600, MUTED, Align::Left);
                let ob = R::new(w - 140.0, 8.0, 128.0, 26.0);
                self.pg.text("Open in Explorer ›", ob, 12.0, 600, C::rgb(0xff7a59), Align::Right);
                self.pop_hits.push((ob, PAct::OpenFolder));
                if self.pop_files.is_empty() { self.pg.text("This folder is empty.", R::new(14.0, 50.0, w - 28.0, 20.0), 12.5, 400, MUTED, Align::Left); }
                let files = self.pop_files.clone();
                for (k, (path, name, _dir)) in files.iter().take(20).enumerate() {
                    let r = R::new(10.0 + (k % 4) as f32 * 88.0, 42.0 + (k / 4) as f32 * 80.0, 84.0, 76.0);
                    if self.pop_hover == Some(PAct::Open(k)) { self.pg.rrect(r, 10.0, C(0xffffff, 0.08)); }
                    match self.picon_bmp(path) { Some(b) => self.pg.bitmap(&b, R::new(r.cx() - 18.0, r.y + 8.0, 36.0, 36.0), 0.0), None => self.pg.rrect(R::new(r.cx() - 16.0, r.y + 10.0, 32.0, 32.0), 6.0, CARD2) }
                    self.pg.text(name, R::new(r.x + 4.0, r.y + 50.0, r.w - 8.0, 18.0), 11.0, 400, TEXT, Align::Center);
                    self.pop_hits.push((r, PAct::Open(k)));
                }
            }
            let _ = self.pg.end();
            // place above the bar, centred on the icon
            let pw = (w * self.scale).round() as i32;
            let ph = (h * self.scale).round() as i32;
            let dock_x = self.mon.left + ((self.mon.right - self.mon.left) as f32 - self.win_w * self.scale) as i32 / 2;
            let ax = dock_x + (self.pop_anchor * self.scale) as i32;
            let px = (ax - pw / 2).clamp(self.mon.left + 8, self.mon.right - pw - 8);
            let py = self.mon.bottom - ((self.win_h - self.bar.y + 12.0) * self.scale) as i32 - ph;
            let _ = SetWindowPos(self.popup, HWND_TOPMOST, px, py, pw, ph, SWP_NOACTIVATE | SWP_SHOWWINDOW);
            let _ = InvalidateRect(self.popup, None, false);
            // live previews drawn by Windows itself into the popup
            if keep { return; }
            for (h, r) in thumb_rects {
                if let Ok(t) = DwmRegisterThumbnail(self.popup, HWND(h as _)) {
                    let size = DwmQueryThumbnailSourceSize(t).unwrap_or_default();
                    let (bw, bh) = (r.w * self.scale, r.h * self.scale);
                    let k = if size.cx > 0 && size.cy > 0 { (bw / size.cx as f32).min(bh / size.cy as f32) } else { 1.0 };
                    let (tw, th) = (size.cx as f32 * k, size.cy as f32 * k);
                    let left = (r.x * self.scale + (bw - tw) / 2.0) as i32;
                    let top = (r.y * self.scale + (bh - th) / 2.0) as i32;
                    let props = DWM_THUMBNAIL_PROPERTIES {
                        dwFlags: DWM_TNP_RECTDESTINATION | DWM_TNP_VISIBLE | DWM_TNP_SOURCECLIENTAREAONLY | DWM_TNP_OPACITY,
                        rcDestination: RECT { left, top, right: left + tw as i32, bottom: top + th as i32 },
                        opacity: 255, fVisible: TRUE, fSourceClientAreaOnly: FALSE, ..Default::default()
                    };
                    let _ = DwmUpdateThumbnailProperties(t, &props);
                    self.thumbs.push(t);
                }
            }
        }
    }
    pub fn paint_popup(&self) {
        unsafe {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(self.popup, &mut ps);
            self.pg.blit(hdc);
            let _ = EndPaint(self.popup, &ps);
        }
    }
    fn pop_at(&self, l: LPARAM) -> Option<PAct> {
        let (x, y) = self.dip(l);
        self.pop_hits.iter().rev().find(|(r, _)| r.contains(x, y)).map(|(_, a)| *a)
    }
    fn redraw_popup(&mut self, pins: &[Pin]) {
        match self.pop.clone() {
            Pop::Previews(k) => { if let Some(it) = self.items.iter().find(|i| i.kind == k).cloned() { if it.wins.is_empty() { self.hide_popup(); } else { self.draw_popup(Some(&it), None); } } else { self.hide_popup(); } }
            Pop::Stack(id) => { if let Some(p) = pins.iter().find(|p| p.id == id).cloned() { self.draw_popup(None, Some(&p)); } }
            Pop::None => {}
        }
    }
    pub fn popup_move(&mut self, l: LPARAM, pins: &[Pin]) {
        if !self.pop_tracking {
            let mut t = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: self.popup, dwHoverTime: 0 };
            unsafe { let _ = TrackMouseEvent(&mut t); }
            self.pop_tracking = true;
        }
        self.pop_inside = true;
        unsafe { let _ = KillTimer(self.hwnd, ID_POPCLOSE); }
        let h = self.pop_at(l);
        if h != self.pop_hover { self.pop_hover = h; self.redraw_popup(pins); }
    }
    pub fn popup_leave(&mut self) {
        self.pop_tracking = false; self.pop_inside = false;
        unsafe { SetTimer(self.hwnd, ID_POPCLOSE, 400, None); }
    }
    pub fn popup_click(&mut self, l: LPARAM, pins: &[Pin]) {
        match self.pop_at(l) {
            Some(PAct::Activate(h)) => { self.hide_popup(); activate(h); }
            Some(PAct::Close(h)) => { close_win(h); }
            Some(PAct::Open(k)) => { if let Some(f) = self.pop_files.get(k) { crate::sys::open(&f.0); } self.hide_popup(); }
            Some(PAct::OpenFolder) => { if let Pop::Stack(id) = self.pop { if let Some(p) = pins.iter().find(|p| p.id == id) { crate::sys::open(&p.path); } } self.hide_popup(); }
            None => {}
        }
    }
    pub fn popclose_timer(&mut self) {
        unsafe { let _ = KillTimer(self.hwnd, ID_POPCLOSE); }
        if !self.pop_inside && !self.inside { self.hide_popup(); }
    }
    /// After windows changed: refresh an open preview (a window may have closed).
    pub fn after_scan(&mut self, pins: &[Pin]) { if matches!(self.pop, Pop::Previews(_)) { self.build(pins); self.redraw_popup(pins); } }
    pub fn take_drops(&self) -> Vec<String> {
        let evs: Vec<crate::dnd::DropEvent> = self.drops.lock().map(|mut q| q.drain(..).collect()).unwrap_or_default();
        evs.into_iter().flat_map(|e| match e { crate::dnd::DropEvent::Drop(p) => p, _ => vec![] }).collect()
    }
    pub fn show(&self, on: bool) {
        unsafe {
            if on { let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE); let _ = SetWindowPos(self.hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE); }
            else { let _ = ShowWindow(self.hwnd, SW_HIDE); let _ = ShowWindow(self.popup, SW_HIDE); }
        }
    }
}

/// Windows reports a window change: re-read the list a moment later (changes come in bursts).
unsafe extern "system" fn win_event(_: HWINEVENTHOOK, _event: u32, hwnd: HWND, idobject: i32, idchild: i32, _: u32, _: u32) {
    if idobject != OBJID_WINDOW.0 || idchild != 0 || hwnd.0.is_null() { return; }
    if DOCK_HWND != 0 { let _ = PostMessageW(HWND(DOCK_HWND as _), WM_APP_DOCKSCAN, WPARAM(0), LPARAM(0)); }
}
