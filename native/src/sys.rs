//! Windows bits: volume, full-screen check, shell actions, start-with-Windows, dark mode, a small text prompt.
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume;
use windows::Win32::Media::Audio::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Registry::*;
use windows::Win32::System::Shutdown::LockWorkStation;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() }

// ------------------------------------------------------------ volume
unsafe fn endpoint() -> Option<IAudioEndpointVolume> {
    let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
    let dev = en.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
    dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None).ok()
}
pub fn volume() -> Option<(f32, bool)> {
    unsafe {
        let v = endpoint()?;
        Some((v.GetMasterVolumeLevelScalar().ok()?, v.GetMute().ok()?.as_bool()))
    }
}
pub fn set_volume(x: f32) { unsafe { if let Some(v) = endpoint() { let _ = v.SetMasterVolumeLevelScalar(x.clamp(0.0, 1.0), std::ptr::null()); } } }
pub fn toggle_mute() { unsafe { if let Some(v) = endpoint() { if let Ok(m) = v.GetMute() { let _ = v.SetMute(!m.as_bool(), std::ptr::null()); } } } }

// ------------------------------------------------------------ glass: blur behind a window, cut to a shape
#[repr(C)]
struct AccentPolicy { state: i32, flags: i32, gradient: u32, anim: i32 }
#[repr(C)]
struct CompAttr { attrib: i32, data: *mut core::ffi::c_void, size: usize }
type SetCompAttr = unsafe extern "system" fn(HWND, *mut CompAttr) -> BOOL;

/// Ask Windows to blur whatever is behind `hwnd` (Windows 10 and 11). Returns false if this
/// Windows version doesn't offer it; the glass theme then shows as tinted, see-through glass.
pub fn set_blur(hwnd: HWND, on: bool) -> bool {
    use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
    unsafe {
        let Ok(user32) = LoadLibraryW(w!("user32.dll")) else { return false };
        let Some(f) = GetProcAddress(user32, s!("SetWindowCompositionAttribute")) else { return false };
        let f: SetCompAttr = std::mem::transmute(f);
        let mut policy = AccentPolicy { state: if on { 3 } else { 0 }, flags: 0, gradient: 0, anim: 0 }; // 3 = blur behind
        let mut data = CompAttr { attrib: 19, data: &mut policy as *mut _ as *mut _, size: std::mem::size_of::<AccentPolicy>() }; // 19 = accent policy
        f(hwnd, &mut data).as_bool()
    }
}

/// One shape of a window region: a rectangle in window pixels with rounded corners
/// (`top_round` false keeps the top corners square, for the notch).
#[derive(Clone, Copy, PartialEq)]
pub struct Shape { pub l: i32, pub t: i32, pub r: i32, pub b: i32, pub rad: i32, pub top_round: bool }

/// Cut the window (and its blur) to these shapes. An empty list removes the cut.
pub fn set_shapes(hwnd: HWND, shapes: &[Shape]) {
    unsafe {
        if shapes.is_empty() { let _ = SetWindowRgn(hwnd, None, true); return; }
        let all = CreateRectRgn(0, 0, 0, 0);
        for s in shapes {
            let d = (s.rad * 2).max(1);
            let rr = CreateRoundRectRgn(s.l, s.t, s.r + 1, s.b + 1, d, d);
            let _ = CombineRgn(all, all, rr, RGN_OR);
            let _ = DeleteObject(rr);
            if !s.top_round {
                let top = CreateRectRgn(s.l, s.t, s.r, (s.b - s.rad).max(s.t));
                let _ = CombineRgn(all, all, top, RGN_OR);
                let _ = DeleteObject(top);
            }
        }
        let _ = SetWindowRgn(hwnd, all, true); // the window now owns the region
    }
}

/// Let a normal (non-layered) window show per-pixel transparency, for the glass popups.
pub fn see_through(hwnd: HWND, on: bool) {
    use windows::Win32::Graphics::Dwm::DwmExtendFrameIntoClientArea;
    use windows::Win32::UI::Controls::MARGINS;
    let m = if on { MARGINS { cxLeftWidth: -1, cxRightWidth: -1, cyTopHeight: -1, cyBottomHeight: -1 } } else { MARGINS::default() };
    unsafe { let _ = DwmExtendFrameIntoClientArea(hwnd, &m); }
}

// ------------------------------------------------------------ file icons
/// The large (32 px) shell icon for a file or folder. The caller destroys it.
pub fn file_icon(path: &str) -> Option<HICON> {
    let w = wide(path);
    let mut info = SHFILEINFOW::default();
    unsafe {
        let r = SHGetFileInfoW(PCWSTR(w.as_ptr()), windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES(0), Some(&mut info), std::mem::size_of::<SHFILEINFOW>() as u32, SHGFI_ICON | SHGFI_LARGEICON);
        if r == 0 || info.hIcon.is_invalid() { return None; }
    }
    Some(info.hIcon)
}
pub fn destroy_icon(h: HICON) { unsafe { let _ = DestroyIcon(h); } }

/// Open Explorer with the file selected.
pub fn reveal(path: &str) {
    let args = wide(&format!("/select,\"{}\"", path));
    unsafe { ShellExecuteW(None, w!("open"), w!("explorer.exe"), PCWSTR(args.as_ptr()), PCWSTR::null(), SW_SHOWNORMAL); }
}

// ------------------------------------------------------------ full screen
pub fn foreground_fullscreen(own: HWND) -> bool {
    unsafe {
        let h = GetForegroundWindow();
        if h.0.is_null() || h == own { return false; }
        let mut cls = [0u16; 64];
        let n = GetClassNameW(h, &mut cls) as usize;
        let c = String::from_utf16_lossy(&cls[..n]);
        if c == "Progman" || c == "WorkerW" || c == "Shell_TrayWnd" { return false; }
        let mut r = RECT::default();
        if GetWindowRect(h, &mut r).is_err() { return false; }
        let mon = MonitorFromWindow(h, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if !GetMonitorInfoW(mon, &mut mi).as_bool() { return false; }
        r.left <= mi.rcMonitor.left && r.top <= mi.rcMonitor.top && r.right >= mi.rcMonitor.right && r.bottom >= mi.rcMonitor.bottom
    }
}

// ------------------------------------------------------------ shell
pub fn open(target: &str) {
    let t = wide(target);
    unsafe { ShellExecuteW(None, w!("open"), PCWSTR(t.as_ptr()), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL); }
}
pub fn lock() { unsafe { let _ = LockWorkStation(); } }

const PERSONALIZE: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
fn reg_dword(key: PCWSTR, name: PCWSTR) -> Option<u32> {
    let mut v: u32 = 0;
    let mut len = 4u32;
    unsafe {
        RegGetValueW(HKEY_CURRENT_USER, key, name, RRF_RT_REG_DWORD, None, Some(&mut v as *mut u32 as *mut _), Some(&mut len)).ok().ok()?;
    }
    Some(v)
}
fn set_reg_dword(key: PCWSTR, name: PCWSTR, v: u32) {
    unsafe { let _ = RegSetKeyValueW(HKEY_CURRENT_USER, key, name, REG_DWORD.0, Some(&v as *const u32 as *const _), 4); }
}
/// Flip Windows between light and dark; returns true if it is now dark.
pub fn toggle_dark() -> bool {
    let light = reg_dword(PERSONALIZE, w!("AppsUseLightTheme")).unwrap_or(1);
    let next = if light == 0 { 1 } else { 0 };
    set_reg_dword(PERSONALIZE, w!("AppsUseLightTheme"), next);
    set_reg_dword(PERSONALIZE, w!("SystemUsesLightTheme"), next);
    unsafe {
        let s = wide("ImmersiveColorSet");
        let _ = SendMessageTimeoutW(HWND_BROADCAST, WM_SETTINGCHANGE, WPARAM(0), LPARAM(s.as_ptr() as isize), SMTO_ABORTIFHUNG, 200, None);
    }
    next == 0
}

const RUN: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
pub fn autostart() -> bool {
    unsafe { RegGetValueW(HKEY_CURRENT_USER, RUN, w!("Asmo"), RRF_RT_REG_SZ, None, None, None).is_ok() }
}
pub fn set_autostart(on: bool) {
    unsafe {
        if on {
            let exe = std::env::current_exe().map(|p| p.display().to_string()).unwrap_or_default();
            let v = wide(&format!("\"{}\"", exe));
            let _ = RegSetKeyValueW(HKEY_CURRENT_USER, RUN, w!("Asmo"), REG_SZ.0, Some(v.as_ptr() as *const _), (v.len() * 2) as u32);
        } else {
            let _ = RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, w!("Asmo"));
        }
    }
}

// ------------------------------------------------------------ a small text prompt (city, web search)
struct PromptState { edit: HWND, result: Option<String>, done: bool }
static mut PROMPT: Option<PromptState> = None;

unsafe extern "system" fn prompt_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_COMMAND => {
            let id = (w.0 & 0xffff) as i32;
            #[allow(static_mut_refs)]
            if let Some(p) = PROMPT.as_mut() {
                if id == 1 {
                    let len = GetWindowTextLengthW(p.edit) as usize;
                    let mut buf = vec![0u16; len + 1];
                    GetWindowTextW(p.edit, &mut buf);
                    p.result = Some(String::from_utf16_lossy(&buf[..len]).trim().to_string());
                    p.done = true;
                } else if id == 2 { p.done = true; }
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            #[allow(static_mut_refs)]
            if let Some(p) = PROMPT.as_mut() { p.done = true; }
            LRESULT(0)
        }
        _ => DefWindowProcW(h, m, w, l),
    }
}

/// Ask for a line of text. Blocks (with its own message loop) until OK/Cancel.
pub fn prompt(title: &str, label: &str, initial: &str, scale: f32) -> Option<String> {
    unsafe {
        let inst = GetModuleHandleW(None).ok()?;
        let cls = w!("AsmoPrompt");
        let wc = WNDCLASSW { lpfnWndProc: Some(prompt_proc), hInstance: inst.into(), lpszClassName: cls, hbrBackground: HBRUSH((COLOR_WINDOW.0 + 1) as isize as _), hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), ..Default::default() };
        RegisterClassW(&wc);
        let s = |v: f32| (v * scale) as i32;
        let (w, h) = (s(420.0), s(170.0));
        let sx = GetSystemMetrics(SM_CXSCREEN);
        let t = wide(title);
        let win = CreateWindowExW(WS_EX_TOPMOST | WS_EX_DLGMODALFRAME, cls, PCWSTR(t.as_ptr()), WS_CAPTION | WS_SYSMENU | WS_VISIBLE, (sx - w) / 2, s(160.0), w, h, None, None, inst, None).ok()?;
        let font = CreateFontW(s(-15.0), 0, 0, 0, 400, 0, 0, 0, DEFAULT_CHARSET.0 as u32, OUT_DEFAULT_PRECIS.0 as u32, CLIP_DEFAULT_PRECIS.0 as u32, CLEARTYPE_QUALITY.0 as u32, (FF_DONTCARE.0 | DEFAULT_PITCH.0) as u32, w!("Segoe UI"));
        let lab = wide(label);
        let st = CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), PCWSTR(lab.as_ptr()), WS_CHILD | WS_VISIBLE, s(16.0), s(14.0), s(380.0), s(22.0), win, None, inst, None).ok()?;
        let ini = wide(initial);
        let edit = CreateWindowExW(WS_EX_CLIENTEDGE, w!("EDIT"), PCWSTR(ini.as_ptr()), WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(ES_AUTOHSCROLL as u32), s(16.0), s(40.0), s(372.0), s(28.0), win, None, inst, None).ok()?;
        let ok = CreateWindowExW(WINDOW_EX_STYLE(0), w!("BUTTON"), w!("OK"), WS_CHILD | WS_VISIBLE | WS_TABSTOP | WINDOW_STYLE(BS_DEFPUSHBUTTON as u32), s(216.0), s(84.0), s(84.0), s(30.0), win, HMENU(1 as _), inst, None).ok()?;
        let cancel = CreateWindowExW(WINDOW_EX_STYLE(0), w!("BUTTON"), w!("Cancel"), WS_CHILD | WS_VISIBLE | WS_TABSTOP, s(304.0), s(84.0), s(84.0), s(30.0), win, HMENU(2 as _), inst, None).ok()?;
        for c in [st, edit, ok, cancel] { SendMessageW(c, WM_SETFONT, WPARAM(font.0 as usize), LPARAM(1)); }
        SendMessageW(edit, 0x00B1 /* EM_SETSEL */, WPARAM(0), LPARAM(-1));
        PROMPT = Some(PromptState { edit, result: None, done: false });
        // a quick Alt tap lets this window come to the front and take the keyboard
        keybd_event(VK_MENU.0 as u8, 0, KEYBD_EVENT_FLAGS(0), 0);
        let _ = SetForegroundWindow(win);
        keybd_event(VK_MENU.0 as u8, 0, KEYEVENTF_KEYUP, 0);
        let _ = SetFocus(edit);
        let mut msg = MSG::default();
        #[allow(static_mut_refs)]
        while !PROMPT.as_ref().map(|p| p.done).unwrap_or(true) {
            if !GetMessageW(&mut msg, None, 0, 0).as_bool() { break; }
            if msg.message == WM_KEYDOWN && msg.wParam.0 == VK_RETURN.0 as usize { SendMessageW(win, WM_COMMAND, WPARAM(1), LPARAM(0)); continue; }
            if msg.message == WM_KEYDOWN && msg.wParam.0 == VK_ESCAPE.0 as usize { SendMessageW(win, WM_COMMAND, WPARAM(2), LPARAM(0)); continue; }
            if !IsDialogMessageW(win, &msg).as_bool() { let _ = TranslateMessage(&msg); DispatchMessageW(&msg); }
        }
        let _ = DestroyWindow(win);
        let _ = DeleteObject(font);
        #[allow(static_mut_refs)]
        let r = PROMPT.take().and_then(|p| p.result);
        r.filter(|s| !s.is_empty())
    }
}
