//! Live wallpaper: a window placed behind the desktop icons that plays a video (Media Foundation, decoded
//! on the graphics card) or draws one of Asmo's own animated wallpapers (Direct2D on the graphics card).
use std::time::Instant;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::UI::WindowsAndMessaging::*;

pub const WM_APP_WALLEVENT: u32 = WM_APP + 20;
pub const ID_FRAME: usize = 30;
pub const GENERATED: [&str; 2] = ["Aurora", "Drift"];

/// Media Engine tells us when the video is ready (to crop it to the screen) or failed.
#[implement(IMFMediaEngineNotify)]
struct Notify { hwnd: isize }
impl IMFMediaEngineNotify_Impl for Notify_Impl {
    fn EventNotify(&self, event: u32, _p1: usize, _p2: u32) -> Result<()> {
        unsafe { let _ = PostMessageW(HWND(self.hwnd as _), WM_APP_WALLEVENT, WPARAM(event as usize), LPARAM(0)); }
        Ok(())
    }
}

struct Particle { x: f32, y: f32, vx: f32, vy: f32, r: f32 }

pub struct Live {
    pub hwnd: HWND,
    pub name: String,
    pub error: Option<String>,
    engine: Option<IMFMediaEngine>,
    _device: Option<ID3D11Device>,
    _manager: Option<IMFDXGIDeviceManager>,
    // Asmo's own animated wallpapers
    generated: Option<usize>,
    factory: Option<ID2D1Factory>,
    rt: Option<ID2D1HwndRenderTarget>,
    particles: Vec<Particle>,
    start: Instant,
    pub paused: bool,
    fit: u8,
    w: i32,
    h: i32,
}

static mut MF_STARTED: bool = false;

/// The window behind the desktop icons that wallpapers draw into.
unsafe fn wallpaper_host() -> Option<HWND> {
    let progman = FindWindowW(w!("Progman"), PCWSTR::null()).ok()?;
    let mut r = 0usize;
    // ask Explorer to create the layer that sits between the wallpaper and the icons
    let _ = SendMessageTimeoutW(progman, 0x052C, WPARAM(0xD), LPARAM(0x1), SMTO_NORMAL, 1000, Some(&mut r));
    let _ = SendMessageTimeoutW(progman, 0x052C, WPARAM(0), LPARAM(0), SMTO_NORMAL, 1000, Some(&mut r));
    // newer Windows 11: that layer is a child of Progman
    if let Ok(w) = FindWindowExW(progman, None, w!("WorkerW"), PCWSTR::null()) { return Some(w); }
    // older Windows: a separate WorkerW just after the one holding the icons
    unsafe extern "system" fn cb(h: HWND, l: LPARAM) -> BOOL {
        if FindWindowExW(h, None, w!("SHELLDLL_DefView"), PCWSTR::null()).is_ok() {
            if let Ok(w) = FindWindowExW(None, h, w!("WorkerW"), PCWSTR::null()) { *(l.0 as *mut HWND) = w; }
        }
        TRUE
    }
    let mut found = HWND::default();
    let _ = EnumWindows(Some(cb), LPARAM(&mut found as *mut HWND as isize));
    if found.0.is_null() { None } else { Some(found) }
}

fn file_url(path: &str) -> String {
    let mut u = String::from("file:///");
    for ch in path.chars() {
        match ch {
            '\\' => u.push('/'),
            ' ' => u.push_str("%20"), '#' => u.push_str("%23"), '%' => u.push_str("%25"), '?' => u.push_str("%3F"),
            c => u.push(c),
        }
    }
    u
}

impl Live {
    /// Create the wallpaper window behind the desktop icons, covering the primary screen.
    pub unsafe fn new(inst: HINSTANCE, fit: u8) -> Result<Live> {
        let wc = WNDCLASSW { lpfnWndProc: Some(crate::wall_proc), hInstance: inst, lpszClassName: w!("AsmoWallpaper"), hbrBackground: HBRUSH(GetStockObject(BLACK_BRUSH).0), ..Default::default() };
        RegisterClassW(&wc);
        let mon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(mon, &mut mi);
        let m = mi.rcMonitor;
        let (w, h) = (m.right - m.left, m.bottom - m.top);
        let hwnd = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, w!("AsmoWallpaper"), w!("Asmo wallpaper"), WS_POPUP, m.left, m.top, w, h, None, None, inst, None)?;
        match wallpaper_host() {
            Some(host) => {
                SetParent(hwnd, host)?;
                SetWindowLongW(hwnd, GWL_STYLE, (WS_CHILD | WS_VISIBLE).0 as i32);
                let mut p = POINT { x: m.left, y: m.top };
                let _ = ScreenToClient(host, &mut p);
                let _ = SetWindowPos(hwnd, HWND_BOTTOM, p.x, p.y, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
            }
            None => {
                // fallback: just above the desktop (the icons will be hidden behind it)
                if let Ok(desk) = FindWindowW(w!("Progman"), PCWSTR::null()) { SetWindowLongPtrW(hwnd, GWLP_HWNDPARENT, desk.0 as isize); }
                let _ = SetWindowPos(hwnd, HWND_BOTTOM, m.left, m.top, w, h, SWP_NOACTIVATE | SWP_SHOWWINDOW);
            }
        }
        Ok(Live { hwnd, name: String::new(), error: None, engine: None, _device: None, _manager: None, generated: None, factory: None, rt: None, particles: Vec::new(), start: Instant::now(), paused: false, fit, w, h })
    }

    /// Play a video file, looping, decoded on the graphics card.
    pub unsafe fn play_video(&mut self, path: &str, sound: bool) -> Result<()> {
        self.stop_content();
        if !MF_STARTED { MFStartup(MF_VERSION, MFSTARTUP_FULL)?; MF_STARTED = true; }
        // a Direct3D device lets Media Foundation use the GPU's video decoder
        let mut device = None;
        let _ = D3D11CreateDevice(None, D3D_DRIVER_TYPE_HARDWARE, HMODULE::default(), D3D11_CREATE_DEVICE_VIDEO_SUPPORT | D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION, Some(&mut device), None, None);
        let mut attrs: Option<IMFAttributes> = None;
        MFCreateAttributes(&mut attrs, 4)?;
        let attrs = attrs.ok_or(Error::from(E_FAIL))?;
        let notify: IMFMediaEngineNotify = Notify { hwnd: self.hwnd.0 as isize }.into();
        attrs.SetUnknown(&MF_MEDIA_ENGINE_CALLBACK, &notify)?;
        attrs.SetUINT64(&MF_MEDIA_ENGINE_PLAYBACK_HWND, self.hwnd.0 as u64)?;
        attrs.SetUINT32(&MF_MEDIA_ENGINE_VIDEO_OUTPUT_FORMAT, DXGI_FORMAT_B8G8R8A8_UNORM.0 as u32)?;
        if let Some(dev) = &device {
            if let Ok(mt) = dev.cast::<ID3D11Multithread>() { let _ = mt.SetMultithreadProtected(true); }
            let mut token = 0u32;
            let mut mgr: Option<IMFDXGIDeviceManager> = None;
            if MFCreateDXGIDeviceManager(&mut token, &mut mgr).is_ok() {
                if let Some(m) = &mgr { if m.ResetDevice(dev, token).is_ok() { let _ = attrs.SetUnknown(&MF_MEDIA_ENGINE_DXGI_MANAGER, m); } }
            }
            self._manager = mgr;
        }
        self._device = device;
        let factory: IMFMediaEngineClassFactory = windows::Win32::System::Com::CoCreateInstance(&CLSID_MFMediaEngineClassFactory, None, windows::Win32::System::Com::CLSCTX_INPROC_SERVER)?;
        let engine = factory.CreateInstance(0, &attrs)?;
        engine.SetMuted(!sound)?;
        engine.SetLoop(true)?;
        engine.SetAutoPlay(true)?;
        engine.SetSource(&BSTR::from(file_url(path)))?;
        let _ = engine.Play();
        self.engine = Some(engine);
        self.paused = false;
        self.error = None;
        self.name = std::path::Path::new(path).file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        Ok(())
    }

    /// One of Asmo's own animated wallpapers, drawn on the graphics card.
    pub unsafe fn play_generated(&mut self, which: usize) -> Result<()> {
        self.stop_content();
        let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
        let props = D2D1_RENDER_TARGET_PROPERTIES { r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT, pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE }, dpiX: 96.0, dpiY: 96.0, ..Default::default() };
        let hp = D2D1_HWND_RENDER_TARGET_PROPERTIES { hwnd: self.hwnd, pixelSize: D2D_SIZE_U { width: self.w as u32, height: self.h as u32 }, presentOptions: D2D1_PRESENT_OPTIONS_NONE };
        self.rt = Some(factory.CreateHwndRenderTarget(&props, &hp)?);
        self.factory = Some(factory);
        self.generated = Some(which.min(GENERATED.len() - 1));
        self.name = GENERATED[which.min(GENERATED.len() - 1)].to_string();
        // Drift: particles spread across the screen with slow random drift
        let mut seed: u32 = 0x9e3779b9;
        let mut rnd = || { seed ^= seed << 13; seed ^= seed >> 17; seed ^= seed << 5; (seed as f32) / (u32::MAX as f32) };
        self.particles = (0..80).map(|_| Particle { x: rnd() * self.w as f32, y: rnd() * self.h as f32, vx: (rnd() - 0.5) * 18.0, vy: (rnd() - 0.5) * 18.0, r: 1.2 + rnd() * 2.2 }).collect();
        self.start = Instant::now();
        self.paused = false;
        self.error = None;
        SetTimer(self.hwnd, ID_FRAME, 33, None); // about 30 frames a second
        Ok(())
    }

    unsafe fn stop_content(&mut self) {
        if let Some(e) = self.engine.take() { let _ = e.Shutdown(); }
        self._manager = None; self._device = None;
        let _ = KillTimer(self.hwnd, ID_FRAME);
        self.rt = None; self.factory = None; self.generated = None;
    }

    pub fn set_paused(&mut self, p: bool) {
        if p == self.paused { return; }
        self.paused = p;
        unsafe {
            if let Some(e) = &self.engine { let _ = if p { e.Pause() } else { e.Play() }; }
            if self.generated.is_some() { if p { let _ = KillTimer(self.hwnd, ID_FRAME); } else { SetTimer(self.hwnd, ID_FRAME, 33, None); } }
        }
    }
    pub fn set_sound(&self, on: bool) { if let Some(e) = &self.engine { unsafe { let _ = e.SetMuted(!on); } } }
    pub fn set_fit(&mut self, fit: u8) { self.fit = fit; self.update_rect(); }

    /// Crop or fit the video to the screen.
    pub fn update_rect(&self) {
        let Some(e) = &self.engine else { return };
        unsafe {
            let (mut vw, mut vh) = (0u32, 0u32);
            if e.GetNativeVideoSize(Some(&mut vw), Some(&mut vh)).is_err() || vw == 0 || vh == 0 { return; }
            let (sw, sh) = (self.w as f32, self.h as f32);
            let (vw, vh) = (vw as f32, vh as f32);
            let mut src = MFVideoNormalizedRect { left: 0.0, top: 0.0, right: 1.0, bottom: 1.0 };
            let mut dst = RECT { left: 0, top: 0, right: self.w, bottom: self.h };
            match self.fit {
                0 => { // fill: crop the video to the screen's shape
                    let k = (sw / vw).max(sh / vh);
                    let (cw, ch) = ((sw / k) / vw, (sh / k) / vh);
                    src = MFVideoNormalizedRect { left: (1.0 - cw) / 2.0, top: (1.0 - ch) / 2.0, right: (1.0 + cw) / 2.0, bottom: (1.0 + ch) / 2.0 };
                }
                1 => { // fit: show all of it, with bars
                    let k = (sw / vw).min(sh / vh);
                    let (w, h) = ((vw * k) as i32, (vh * k) as i32);
                    dst = RECT { left: (self.w - w) / 2, top: (self.h - h) / 2, right: (self.w + w) / 2, bottom: (self.h + h) / 2 };
                }
                _ => {} // stretch
            }
            let black = MFARGB { rgbBlue: 0, rgbGreen: 0, rgbRed: 0, rgbAlpha: 255 };
            if let Ok(ex) = e.cast::<IMFMediaEngineEx>() { let _ = ex.UpdateVideoStream(Some(&src), Some(&dst), Some(&black)); }
        }
    }

    /// A Media Engine event arrived.
    pub fn on_event(&mut self, ev: u32) {
        if ev == MF_MEDIA_ENGINE_EVENT_LOADEDMETADATA.0 as u32 || ev == MF_MEDIA_ENGINE_EVENT_FORMATCHANGE.0 as u32 { self.update_rect(); }
        if ev == MF_MEDIA_ENGINE_EVENT_ERROR.0 as u32 {
            self.error = Some("This video can't be played. It may need a codec from the Microsoft Store (HEVC or VP9 Video Extensions).".into());
        }
    }

    // ------------------------------------------------------------ Asmo's own animated wallpapers
    pub fn frame(&mut self) {
        let (Some(rt), Some(which)) = (self.rt.clone(), self.generated) else { return };
        let t = self.start.elapsed().as_secs_f32();
        let (w, h) = (self.w as f32, self.h as f32);
        unsafe {
            rt.BeginDraw();
            match which {
                0 => {
                    // Aurora: big soft lights drifting slowly over a deep blue
                    rt.Clear(Some(&col(0x070a14, 1.0)));
                    let lights = [(0x2dd4bf, 0.05, 0.0), (0x8b5cf6, 0.037, 1.7), (0xff7a59, 0.029, 3.1), (0x3b82f6, 0.043, 4.4)];
                    for (i, (c, speed, ph)) in lights.iter().enumerate() {
                        let cx = w * (0.5 + 0.38 * (t * speed + ph).sin());
                        let cy = h * (0.5 + 0.34 * (t * speed * 1.3 + ph * 0.7 + i as f32).cos());
                        let r = w.max(h) * (0.42 + 0.06 * (t * 0.07 + ph).sin());
                        if let Some(b) = radial(&rt, cx, cy, r, *c, 0.55) {
                            rt.FillEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { x: cx, y: cy }, radiusX: r, radiusY: r }, &b);
                        }
                    }
                }
                _ => {
                    // Drift: small lights floating, joined by faint lines when close
                    rt.Clear(Some(&col(0x05060a, 1.0)));
                    if let Some(b) = radial(&rt, w * 0.5, h * 1.1, w.max(h) * 0.8, 0x1e293b, 0.9) {
                        rt.FillEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { x: w * 0.5, y: h * 1.1 }, radiusX: w.max(h) * 0.8, radiusY: w.max(h) * 0.8 }, &b);
                    }
                    let dt = 0.033;
                    for p in self.particles.iter_mut() {
                        p.x += p.vx * dt; p.y += p.vy * dt;
                        if p.x < -10.0 { p.x = w + 10.0 } else if p.x > w + 10.0 { p.x = -10.0 }
                        if p.y < -10.0 { p.y = h + 10.0 } else if p.y > h + 10.0 { p.y = -10.0 }
                    }
                    if let Ok(br) = rt.CreateSolidColorBrush(&col(0xffffff, 1.0), None) {
                        let reach = 140.0;
                        for i in 0..self.particles.len() {
                            for j in i + 1..self.particles.len() {
                                let (a, b) = (&self.particles[i], &self.particles[j]);
                                let d = ((a.x - b.x).powi(2) + (a.y - b.y).powi(2)).sqrt();
                                if d < reach {
                                    br.SetColor(&col(0x93c5fd, 0.16 * (1.0 - d / reach)));
                                    rt.DrawLine(D2D_POINT_2F { x: a.x, y: a.y }, D2D_POINT_2F { x: b.x, y: b.y }, &br, 1.0, None);
                                }
                            }
                        }
                        for p in &self.particles {
                            br.SetColor(&col(0xe0f2fe, 0.75));
                            rt.FillEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { x: p.x, y: p.y }, radiusX: p.r, radiusY: p.r }, &br);
                        }
                    }
                }
            }
            if rt.EndDraw(None, None).is_err() {
                // the graphics device was reset (driver update, sleep): start the drawing again
                let _ = self.play_generated(which);
            }
        }
    }

    pub fn destroy(&mut self) {
        unsafe {
            self.stop_content();
            let _ = DestroyWindow(self.hwnd);
        }
        refresh_desktop();
    }
}

fn col(c: u32, a: f32) -> D2D1_COLOR_F { D2D1_COLOR_F { r: ((c >> 16) & 255) as f32 / 255.0, g: ((c >> 8) & 255) as f32 / 255.0, b: (c & 255) as f32 / 255.0, a } }
unsafe fn radial(rt: &ID2D1HwndRenderTarget, cx: f32, cy: f32, r: f32, c: u32, a: f32) -> Option<ID2D1RadialGradientBrush> {
    let stops = [D2D1_GRADIENT_STOP { position: 0.0, color: col(c, a) }, D2D1_GRADIENT_STOP { position: 0.55, color: col(c, a * 0.35) }, D2D1_GRADIENT_STOP { position: 1.0, color: col(c, 0.0) }];
    let coll = rt.CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP).ok()?;
    rt.CreateRadialGradientBrush(&D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES { center: D2D_POINT_2F { x: cx, y: cy }, gradientOriginOffset: D2D_POINT_2F { x: 0.0, y: 0.0 }, radiusX: r, radiusY: r }, None, &coll).ok()
}

// ------------------------------------------------------------ the normal Windows wallpaper
pub fn current_wallpaper() -> String {
    let mut buf = [0u16; 1024];
    unsafe { let _ = SystemParametersInfoW(SPI_GETDESKWALLPAPER, buf.len() as u32, Some(buf.as_mut_ptr() as *mut _), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)); }
    let n = buf.iter().position(|c| *c == 0).unwrap_or(0);
    String::from_utf16_lossy(&buf[..n])
}
pub fn set_wallpaper(path: &str) -> bool {
    let w: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe { SystemParametersInfoW(SPI_SETDESKWALLPAPER, 0, Some(w.as_ptr() as *mut _), SPIF_UPDATEINIFILE | SPIF_SENDCHANGE).is_ok() }
}
/// Repaint the desktop after the live wallpaper window goes away.
pub fn refresh_desktop() { let cur = current_wallpaper(); if !cur.is_empty() { let _ = set_wallpaper(&cur); } }

/// Should a live wallpaper pause right now? Returns the reason, if so.
pub fn pause_reason(on_max: bool, on_battery: bool, own: &[HWND]) -> Option<&'static str> {
    unsafe {
        let fg = GetForegroundWindow();
        if !fg.0.is_null() && !own.contains(&fg) {
            if crate::sys::foreground_fullscreen(HWND::default()) { return Some("a full-screen app is open"); }
            if on_max && IsZoomed(fg).as_bool() {
                let prim = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
                if MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST) == prim { return Some("an app is maximized"); }
            }
        }
        if on_battery {
            let mut ps = windows::Win32::System::Power::SYSTEM_POWER_STATUS::default();
            if windows::Win32::System::Power::GetSystemPowerStatus(&mut ps).is_ok() && ps.ACLineStatus == 0 { return Some("on battery"); }
        }
    }
    None
}
