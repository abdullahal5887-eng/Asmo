//! Desktop widgets: small panels on the desktop, above the wallpaper and under your windows.
//! Date & week, clock, weather, system meters, month calendar, now playing. Drag to move.
//! All widgets share one drawing surface and redraw only when what they show changes.
use crate::data;
use crate::gfx::{Align, Gfx, C, R};
use crate::media::Media;
use crate::net::{weather_label, Weather};
use crate::Settings;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
use windows::Win32::System::SystemInformation::{GetTickCount64, GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::GetSystemTimes;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::*;

pub const COUNT: usize = 6;
pub const NAMES: [&str; COUNT] = ["Date & week", "Clock", "Weather", "System meters", "Month calendar", "Now playing"];
const SIZES: [(f32, f32); COUNT] = [(300.0, 156.0), (300.0, 118.0), (300.0, 156.0), (300.0, 122.0), (300.0, 270.0), (300.0, 100.0)];
const SCALES: [f32; 3] = [0.85, 1.0, 1.25];
const TEXT: C = C::rgb(0xf2f2f4);
const MUTED: C = C::rgb(0xa1a1ab);
const DIM: C = C::rgb(0x5a5a63);
const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

/// What a click on a widget asks for.
#[derive(Clone, Copy, PartialEq)]
pub enum WAct { Media(u8), OpenTab(u8), TaskManager }

/// Everything the widgets show, gathered by the app for each update.
pub struct Ctx<'a> {
    pub s: &'a Settings,
    pub m: &'a Media,
    pub weather: Option<Weather>,
    pub reminder_days: std::collections::HashSet<u64>,
    pub accent: u32,
}

struct Widget { kind: usize, hwnd: HWND, sig: String, hits: Vec<(R, WAct)>, k: f32, x: i32, y: i32 }

pub struct Widgets {
    list: Vec<Widget>,
    g: Gfx,
    art: Option<ID2D1Bitmap>,
    art_gen: u32,
    cpu_prev: (u64, u64),
    cpu: f32,
    mon: RECT,
    work: RECT,
    scale: f32,
    drag: Option<(usize, i32, i32, i32, i32, bool)>, // widget, grab offset x/y, start x/y, moved
    pub moved: Option<(usize, f32, f32)>,             // a widget the user just moved: (kind, x, y) in DIPs from the screen's corner
}

fn ft(f: windows::Win32::Foundation::FILETIME) -> u64 { ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64 }

impl Widgets {
    pub fn new(inst: HINSTANCE) -> Result<Widgets> {
        unsafe {
            let wc = WNDCLASSW { lpfnWndProc: Some(crate::widget_proc), hInstance: inst, lpszClassName: w!("AsmoWidget"), hCursor: LoadCursorW(None, IDC_ARROW)?, ..Default::default() };
            RegisterClassW(&wc);
        }
        let mut w = Widgets { list: Vec::new(), g: unsafe { Gfx::new()? }, art: None, art_gen: 0, cpu_prev: (0, 0), cpu: 0.0, mon: RECT::default(), work: RECT::default(), scale: 1.0, drag: None, moved: None };
        w.place();
        Ok(w)
    }
    pub fn place(&mut self) {
        unsafe {
            let mon = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
            let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
            let _ = GetMonitorInfoW(mon, &mut mi);
            self.mon = mi.rcMonitor; self.work = mi.rcWork;
            let (mut dx, mut dy) = (96u32, 96u32);
            let _ = windows::Win32::UI::HiDpi::GetDpiForMonitor(mon, windows::Win32::UI::HiDpi::MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
            self.scale = dx as f32 / 96.0;
        }
    }
    pub fn owns(&self, h: HWND) -> bool { self.list.iter().any(|w| w.hwnd == h) }
    fn idx(&self, h: HWND) -> Option<usize> { self.list.iter().position(|w| w.hwnd == h) }

    /// Create or remove widget windows to match the settings, and put each where it belongs.
    pub fn sync(&mut self, s: &Settings) {
        let inst: HINSTANCE = unsafe { windows::Win32::System::LibraryLoader::GetModuleHandleW(None).map(|m| m.into()).unwrap_or_default() };
        // remove the ones switched off
        let mut keep = Vec::new();
        for w in self.list.drain(..) {
            if s.widgets_on.get(w.kind).copied().unwrap_or(false) { keep.push(w); } else { unsafe { let _ = DestroyWindow(w.hwnd); } }
        }
        self.list = keep;
        for kind in 0..COUNT {
            if !s.widgets_on.get(kind).copied().unwrap_or(false) || self.list.iter().any(|w| w.kind == kind) { continue; }
            unsafe {
                let Ok(h) = CreateWindowExW(WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE, w!("AsmoWidget"), w!("Asmo widget"), WS_POPUP, 0, 0, 10, 10, None, None, inst, None) else { continue };
                // owned by the desktop: always just above it, under every app window, and still there after Win+D
                if let Ok(desk) = FindWindowW(w!("Progman"), PCWSTR::null()) { SetWindowLongPtrW(h, GWLP_HWNDPARENT, desk.0 as isize); }
                self.list.push(Widget { kind, hwnd: h, sig: String::new(), hits: Vec::new(), k: 1.0, x: 0, y: 0 });
            }
        }
        self.list.sort_by_key(|w| w.kind);
        self.layout(s);
    }

    /// Positions: saved ones, or a tidy column on the right of the screen.
    fn layout(&mut self, s: &Settings) {
        let k = SCALES[s.widget_size.min(2) as usize] * self.scale;
        let mut y = self.work.top + (90.0 * self.scale) as i32;
        let margin = (24.0 * self.scale) as i32;
        for w in self.list.iter_mut() {
            w.k = k;
            let (bw, bh) = SIZES[w.kind];
            let (pw, ph) = ((bw * k) as i32, (bh * k) as i32);
            match s.widget_pos.get(w.kind).copied().flatten() {
                Some((x, yy)) => {
                    w.x = (self.mon.left + (x * self.scale) as i32).clamp(self.mon.left, self.mon.right - pw);
                    w.y = (self.mon.top + (yy * self.scale) as i32).clamp(self.mon.top, self.mon.bottom - ph);
                }
                None => { w.x = self.work.right - margin - pw; w.y = y; y += ph + (14.0 * self.scale) as i32; }
            }
            w.sig.clear();
        }
    }

    pub fn destroy(&mut self) { for w in self.list.drain(..) { unsafe { let _ = DestroyWindow(w.hwnd); } } }

    fn sample_cpu(&mut self) {
        let (mut idle, mut kern, mut user) = Default::default();
        unsafe { if GetSystemTimes(Some(&mut idle), Some(&mut kern), Some(&mut user)).is_err() { return; } }
        let (i, t) = (ft(idle), ft(kern) + ft(user));
        let (pi, pt) = self.cpu_prev;
        if pt > 0 && t > pt { self.cpu = (1.0 - (i - pi) as f32 / (t - pt) as f32).clamp(0.0, 1.0); }
        self.cpu_prev = (i, t);
    }

    /// Redraw the widgets whose content changed (or all of them with `force`).
    pub fn update(&mut self, c: &Ctx, art_bytes: Option<&[u8]>, art_gen: u32, force: bool) {
        if self.list.iter().any(|w| w.kind == 3) { self.sample_cpu(); }
        if art_gen != self.art_gen { self.art_gen = art_gen; self.art = art_bytes.and_then(|b| self.g.image(b, 200)); }
        for i in 0..self.list.len() {
            let sig = self.signature(i, c);
            if !force && sig == self.list[i].sig { continue; }
            self.list[i].sig = sig;
            self.draw(i, c);
        }
    }

    fn signature(&self, i: usize, c: &Ctx) -> String {
        let (y, m, d, h, mi) = data::now();
        let st = format!("{}{}{}{}{}", c.s.widget_style, c.s.widget_size, c.accent, c.s.glass_tint, c.s.use24h);
        let body = match self.list[i].kind {
            0 => format!("{}{}{}", y, m, d),
            1 => { let sec = if c.s.widget_seconds { unsafe { windows::Win32::System::SystemInformation::GetLocalTime().wSecond } } else { 0 }; format!("{}{}{}", h, mi, sec) }
            2 => c.weather.as_ref().map(|w| format!("{}{}{}{:?}{}", w.temp.round(), w.code, w.hi, w.hours.iter().map(|x| x.2.round() as i32).collect::<Vec<_>>(), c.s.city)).unwrap_or_else(|| c.s.city.clone()),
            3 => { let (ram, disk, bat) = sys_values(); format!("{}{}{}{:?}", (self.cpu * 100.0).round(), ram.0, disk.0, bat) }
            4 => format!("{}{}{}{}", y, m, d, c.reminder_days.len()),
            _ => format!("{}{}{}", c.m.key(), c.m.playing, if c.m.playing { c.m.pos_now() as i64 } else { 0 }),
        };
        format!("{}|{}", st, body)
    }

    // ------------------------------------------------------------ drawing
    fn draw(&mut self, i: usize, c: &Ctx) {
        let kind = self.list[i].kind;
        let (w, h) = SIZES[kind];
        let k = self.list[i].k;
        let style = c.s.widget_style.min(2);
        let ac = C::rgb(c.accent);
        let mut hits = Vec::new();
        unsafe {
            if self.g.resize(w, h, k).is_err() { return; }
            self.g.begin();
            self.g.translate(0.0, 0.0);
            let box_ = R::new(0.0, 0.0, w, h);
            match style {
                0 => { self.g.rrect(box_, 20.0, C(0x0e0e12, 0.80)); self.g.rrect_line(box_.inset(0.5), 20.0, C(0xffffff, 0.08), 1.0); }
                1 => {
                    let a = [0.30, 0.48, 0.66][c.s.glass_tint.min(2) as usize];
                    self.g.rrect(box_, 20.0, C(0x0b0b10, a));
                    self.g.rrect_grad(box_, 20.0, &crate::ui::SHEEN);
                    self.g.rrect_line(box_.inset(0.5), 20.0, C(0xffffff, 0.16), 1.0);
                }
                // minimal: no visible background, but nearly-invisible pixels so the whole widget can be grabbed
                _ => self.g.rrect(box_, 20.0, C(0x000000, 0.004)),
            }
            let p = Painter { minimal: style == 2 };
            match kind {
                0 => self.date_week(&p, box_, ac),
                1 => self.clock(&p, box_, ac, c),
                2 => self.weather(&p, box_, c),
                3 => self.system(&p, box_, ac),
                4 => self.month(&p, box_, ac, c),
                _ => self.now_playing(&p, box_, ac, c, &mut hits),
            }
            let _ = self.g.end();
            let wd = &mut self.list[i];
            wd.hits = hits;
            self.g.present(wd.hwnd, wd.x, wd.y);
            let _ = ShowWindow(wd.hwnd, SW_SHOWNOACTIVATE);
            let _ = SetWindowPos(wd.hwnd, HWND_BOTTOM, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            crate::sys::set_blur(wd.hwnd, style == 1);
            let r = (20.0 * k).round() as i32;
            crate::sys::set_shapes(wd.hwnd, &if style == 1 { vec![crate::sys::Shape { l: 0, t: 0, r: (w * k).ceil() as i32, b: (h * k).ceil() as i32, rad: r, top_round: true }] } else { vec![] });
        }
    }

    fn date_week(&mut self, p: &Painter, b: R, ac: C) {
        let (y, m, d, _, _) = data::now();
        let g = &mut self.g;
        p.text(g, &d.to_string(), R::new(b.x + 18.0, b.y + 12.0, 96.0, 70.0), 62.0, 300, ac, Align::Left);
        let wd = data::weekday(y, m, d) as usize;
        p.text(g, DAYS[wd], R::new(b.x + 116.0, b.y + 24.0, b.w - 130.0, 26.0), 20.0, 600, TEXT, Align::Left);
        p.text(g, &format!("{} {}", MONTHS[(m as usize + 11) % 12], y), R::new(b.x + 116.0, b.y + 50.0, b.w - 130.0, 20.0), 13.0, 400, MUTED, Align::Left);
        // the week: Monday to Sunday, today lit
        let week = data::iso_week(y, m, d);
        p.text(g, &format!("WEEK {}", week), R::new(b.x + 18.0, b.y + 88.0, 100.0, 18.0), 11.0, 700, MUTED, Align::Left);
        let today = (wd + 6) % 7; // Monday = 0
        let cw = (b.w - 36.0) / 7.0;
        for (i, l) in ["M", "T", "W", "T", "F", "S", "S"].iter().enumerate() {
            let r = R::new(b.x + 18.0 + i as f32 * cw + 2.0, b.y + 108.0, cw - 4.0, 22.0);
            if i == today { g.rrect(r, 11.0, ac); } else if i < today { g.rrect(r, 11.0, C(0xffffff, 0.10)); } else { g.rrect_line(r.inset(0.5), 11.0, C(0xffffff, 0.16), 1.0); }
            p.text(g, l, r, 11.0, 700, if i == today { C::rgb(0x111111) } else { TEXT }, Align::Center);
        }
        // how far through the year
        let (od, yd) = (data::ordinal(y, m, d), data::days_in_year(y));
        let bar = R::new(b.x + 18.0, b.y + 140.0, b.w - 36.0, 4.0);
        g.rrect(bar, 2.0, C(0xffffff, 0.12));
        g.rrect(R::new(bar.x, bar.y, bar.w * od as f32 / yd as f32, bar.h), 2.0, ac);
        p.text(g, &format!("Day {} of {}", od, yd), R::new(b.right() - 130.0, b.y + 88.0, 112.0, 18.0), 11.0, 400, MUTED, Align::Right);
    }

    fn clock(&mut self, p: &Painter, b: R, ac: C, c: &Ctx) {
        let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
        let g = &mut self.g;
        let (hh, ampm) = if c.s.use24h { (format!("{:02}", t.wHour), "") } else { ((if t.wHour % 12 == 0 { 12 } else { t.wHour % 12 }).to_string(), if t.wHour < 12 { "AM" } else { "PM" }) };
        let main = format!("{}:{:02}", hh, t.wMinute);
        let mw = g.measure(&main, 56.0, 300);
        p.text(g, &main, R::new(b.x + 18.0, b.y + 14.0, mw + 4.0, 70.0), 56.0, 300, TEXT, Align::Left);
        let extra = if c.s.widget_seconds { format!(":{:02} {}", t.wSecond, ampm) } else { ampm.to_string() };
        p.text(g, extra.trim(), R::new(b.x + 24.0 + mw, b.y + 44.0, 90.0, 26.0), 18.0, 400, MUTED, Align::Left);
        p.text(g, &format!("{}, {} {}", &DAYS[t.wDayOfWeek as usize % 7][..3], MONTHS[(t.wMonth as usize + 11) % 12], t.wDay), R::new(b.x + 20.0, b.y + 82.0, 180.0, 18.0), 12.5, 400, MUTED, Align::Left);
        // ring: how much of the day has gone
        let frac = (t.wHour as f32 * 60.0 + t.wMinute as f32) / 1440.0;
        let (cx, cy) = (b.right() - 56.0, b.cy());
        g.ring(cx, cy, 34.0, C(0xffffff, 0.12), 6.0);
        g.arc(cx, cy, 34.0, 0.0, 360.0 * frac, ac, 6.0);
        p.text(g, &format!("{}%", (frac * 100.0).round()), R::new(cx - 30.0, cy - 11.0, 60.0, 16.0), 13.0, 700, TEXT, Align::Center);
        p.text(g, "of today", R::new(cx - 30.0, cy + 4.0, 60.0, 12.0), 9.5, 400, MUTED, Align::Center);
    }

    fn weather(&mut self, p: &Painter, b: R, c: &Ctx) {
        let g = &mut self.g;
        if c.s.lat.is_none() {
            p.text(g, "Weather", R::new(b.x + 18.0, b.y + 16.0, b.w - 36.0, 20.0), 13.0, 600, MUTED, Align::Left);
            p.text(g, "Set your city in Asmo's Settings.", R::new(b.x + 18.0, b.y + 50.0, b.w - 36.0, 20.0), 13.0, 400, TEXT, Align::Left);
            return;
        }
        p.text(g, &c.s.city, R::new(b.x + 18.0, b.y + 12.0, b.w - 36.0, 20.0), 12.5, 400, MUTED, Align::Left);
        let Some(w) = &c.weather else { p.text(g, "Loading…", R::new(b.x + 18.0, b.y + 50.0, b.w - 36.0, 20.0), 13.0, 400, TEXT, Align::Left); return; };
        crate::ui::weather_icon_g(g, w.code, b.x + 18.0, b.y + 38.0, 48.0);
        p.text(g, &format!("{}°", w.temp.round()), R::new(b.x + 76.0, b.y + 30.0, 110.0, 50.0), 42.0, 300, TEXT, Align::Left);
        p.text(g, weather_label(w.code), R::new(b.x + 176.0, b.y + 40.0, b.w - 190.0, 18.0), 13.0, 600, TEXT, Align::Left);
        p.text(g, &format!("H {}°  L {}°", w.hi.round(), w.lo.round()), R::new(b.x + 176.0, b.y + 60.0, b.w - 190.0, 16.0), 12.0, 400, MUTED, Align::Left);
        let n = w.hours.len().max(1) as f32;
        let cw = (b.w - 36.0) / n;
        for (i, (hour, code, temp)) in w.hours.iter().enumerate() {
            let x = b.x + 18.0 + i as f32 * cw;
            let label = if c.s.use24h { format!("{:02}", hour) } else { format!("{}{}", if hour % 12 == 0 { 12 } else { hour % 12 }, if *hour < 12 { "a" } else { "p" }) };
            p.text(g, &label, R::new(x, b.y + 96.0, cw, 14.0), 10.5, 400, MUTED, Align::Center);
            crate::ui::weather_icon_g(g, *code, x + cw / 2.0 - 9.0, b.y + 112.0, 18.0);
            p.text(g, &format!("{}°", temp.round()), R::new(x, b.y + 134.0, cw, 14.0), 10.5, 600, TEXT, Align::Center);
        }
    }

    fn system(&mut self, p: &Painter, b: R, ac: C) {
        let (ram, disk, bat) = sys_values();
        let up = unsafe { GetTickCount64() } / 1000;
        let gauges: [(&str, f32, String, String); 4] = [
            ("CPU", self.cpu, format!("{}%", (self.cpu * 100.0).round()), String::new()),
            ("RAM", ram.0 as f32 / 100.0, format!("{}%", ram.0), format!("{:.1}/{:.0} GB", ram.1, ram.2)),
            ("Disk C:", disk.0 as f32 / 100.0, format!("{}%", disk.0), format!("{:.0} GB free", disk.1)),
            match bat { Some(v) => ("Battery", v as f32 / 100.0, format!("{}%", v), String::new()), None => ("Uptime", ((up % 86400) as f32 / 86400.0), if up >= 86400 { format!("{}d", up / 86400) } else { format!("{}h", up / 3600) }, format!("{}h {}m", up / 3600, (up % 3600) / 60)) },
        ];
        let g = &mut self.g;
        let cw = b.w / 4.0;
        for (i, (label, v, val, sub)) in gauges.iter().enumerate() {
            let cx = b.x + cw * (i as f32 + 0.5);
            let cy = b.y + 50.0;
            let hot = *v > 0.85 && *label != "Battery" && *label != "Uptime";
            let low_battery = *label == "Battery" && *v < 0.2;
            let col = if hot || low_battery { C::rgb(0xff5a5a) } else { ac };
            g.ring(cx, cy, 26.0, C(0xffffff, 0.12), 5.0);
            g.arc(cx, cy, 26.0, 0.0, 360.0 * v.clamp(0.0, 1.0), col, 5.0);
            p.text(g, val, R::new(cx - 26.0, cy - 9.0, 52.0, 18.0), 13.0, 700, TEXT, Align::Center);
            p.text(g, label, R::new(cx - cw / 2.0, b.y + 84.0, cw, 16.0), 11.5, 600, TEXT, Align::Center);
            if !sub.is_empty() { p.text(g, sub, R::new(cx - cw / 2.0, b.y + 100.0, cw, 14.0), 9.5, 400, MUTED, Align::Center); }
        }
    }

    fn month(&mut self, p: &Painter, b: R, ac: C, c: &Ctx) {
        let (y, m, d, _, _) = data::now();
        let g = &mut self.g;
        p.text(g, &format!("{} {}", MONTHS[(m as usize + 11) % 12], y), R::new(b.x + 18.0, b.y + 12.0, b.w - 36.0, 22.0), 15.0, 600, TEXT, Align::Left);
        let gx = b.x + 14.0;
        let wk = 30.0;
        let cw = (b.w - 28.0 - wk) / 7.0;
        p.text(g, "Wk", R::new(gx, b.y + 42.0, wk, 16.0), 10.5, 700, ac.a(0.8), Align::Center);
        for (i, l) in ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"].iter().enumerate() {
            p.text(g, l, R::new(gx + wk + i as f32 * cw, b.y + 42.0, cw, 16.0), 10.5, 600, MUTED, Align::Center);
        }
        let first = (data::weekday(y, m, 1) + 6) % 7;
        let (sy, sm, sd) = data::add_days(y, m, 1, -(first as i32));
        for row in 0..6 {
            let (ry, rm, rd) = data::add_days(sy, sm, sd, row * 7);
            let top = b.y + 62.0 + row as f32 * 33.0;
            p.text(g, &data::iso_week(ry, rm, rd).to_string(), R::new(gx, top, wk, 30.0), 11.0, 600, ac.a(0.8), Align::Center);
            for col in 0..7 {
                let (yy, mm, dd) = data::add_days(sy, sm, sd, row * 7 + col);
                let r = R::new(gx + wk + col as f32 * cw + 2.0, top, cw - 4.0, 30.0);
                let today = (yy, mm, dd) == (y, m, d);
                if today { g.rrect(r, 9.0, ac); }
                let colr = if today { C::rgb(0x111111) } else if mm != m { DIM } else { TEXT };
                p.text(g, &dd.to_string(), r, 12.5, if today { 700 } else { 400 }, colr, Align::Center);
                if c.reminder_days.contains(&(data::key(yy, mm, dd, 0, 0) / 10_000)) { g.circle(r.cx(), r.bottom() - 4.0, 2.0, if today { colr } else { ac }); }
            }
        }
    }

    fn now_playing(&mut self, p: &Painter, b: R, ac: C, c: &Ctx, hits: &mut Vec<(R, WAct)>) {
        let art = R::new(b.x + 16.0, b.y + 16.0, 68.0, 68.0);
        let bmp = self.art.clone();
        let g = &mut self.g;
        match (&bmp, c.m.has()) { (Some(bm), true) => g.bitmap(bm, art, 12.0), _ => { g.rrect(art, 12.0, C(0xffffff, 0.08)); crate::ui::icon_g(g, "music", art.x + 22.0, art.y + 22.0, 24.0, MUTED); } }
        let tx = art.right() + 14.0;
        let tw = b.right() - tx - 16.0;
        if !c.m.has() {
            p.text(g, "Nothing playing", R::new(tx, b.y + 26.0, tw, 20.0), 14.0, 600, TEXT, Align::Left);
            p.text(g, "Music from any app shows here", R::new(tx, b.y + 48.0, tw, 18.0), 12.0, 400, MUTED, Align::Left);
            hits.push((b, WAct::OpenTab(1)));
            return;
        }
        p.text(g, &c.m.title, R::new(tx, b.y + 14.0, tw, 20.0), 14.0, 600, TEXT, Align::Left);
        p.text(g, &c.m.artist, R::new(tx, b.y + 33.0, tw, 18.0), 12.0, 400, MUTED, Align::Left);
        if c.m.duration > 0.0 {
            let bar = R::new(tx, b.y + 56.0, tw, 3.0);
            g.rrect(bar, 1.5, C(0xffffff, 0.14));
            g.rrect(R::new(bar.x, bar.y, bar.w * (c.m.pos_now() / c.m.duration).min(1.0) as f32, bar.h), 1.5, ac);
        }
        hits.push((b, WAct::OpenTab(1)));
        for (i, name) in ["prev", if c.m.playing { "pause" } else { "play" }, "next"].iter().enumerate() {
            let r = R::new(tx + i as f32 * 34.0, b.y + 66.0, 26.0, 26.0);
            if i == 1 { g.circle(r.cx(), r.cy(), 13.0, TEXT); } else { g.circle(r.cx(), r.cy(), 13.0, C(0xffffff, 0.10)); }
            crate::ui::icon_g(g, name, r.x + 7.0, r.y + 7.0, 12.0, if i == 1 { C::rgb(0x111111) } else { TEXT });
            hits.push((r, WAct::Media(i as u8)));
        }
    }

    // ------------------------------------------------------------ mouse: drag to move, click, menu
    pub fn button_down(&mut self, h: HWND) {
        let Some(i) = self.idx(h) else { return };
        let mut pt = POINT::default();
        unsafe { let _ = GetCursorPos(&mut pt); SetCapture(h); }
        let w = &self.list[i];
        self.drag = Some((i, pt.x - w.x, pt.y - w.y, pt.x, pt.y, false));
    }
    pub fn mouse_move(&mut self, locked: bool) {
        let Some((i, ox, oy, sx, sy, moved)) = self.drag else { return };
        let mut pt = POINT::default();
        unsafe { let _ = GetCursorPos(&mut pt); }
        let now_moved = moved || (pt.x - sx).abs() + (pt.y - sy).abs() > 5;
        self.drag = Some((i, ox, oy, sx, sy, now_moved));
        if !now_moved || locked { return; }
        let w = &mut self.list[i];
        w.x = pt.x - ox; w.y = pt.y - oy;
        unsafe { let _ = SetWindowPos(w.hwnd, HWND_BOTTOM, w.x, w.y, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE); }
    }
    /// Mouse released: either the end of a move, or a click (returns what it asks for).
    pub fn button_up(&mut self, h: HWND, l: LPARAM, locked: bool) -> Option<WAct> {
        unsafe { let _ = ReleaseCapture(); }
        let (i, _, _, _, _, moved) = self.drag.take()?;
        if moved {
            // a drag never counts as a click; with positions locked the widget simply stays put
            if !locked {
                let w = &self.list[i];
                self.moved = Some((w.kind, (w.x - self.mon.left) as f32 / self.scale, (w.y - self.mon.top) as f32 / self.scale));
            }
            return None;
        }
        let w = self.list.get(self.idx(h)?)?;
        let (x, y) = ((l.0 & 0xffff) as i16 as f32 / w.k, ((l.0 >> 16) & 0xffff) as i16 as f32 / w.k);
        if let Some((_, a)) = w.hits.iter().rev().find(|(r, _)| r.contains(x, y)) { return Some(*a); }
        match w.kind { 0 | 4 => Some(WAct::OpenTab(2)), 2 => Some(WAct::OpenTab(0)), 3 => Some(WAct::TaskManager), _ => None }
    }
    pub fn kind_of(&self, h: HWND) -> Option<usize> { self.idx(h).map(|i| self.list[i].kind) }
    pub fn relayout(&mut self, s: &Settings) { self.place(); self.layout(s); }
}

/// RAM (percent, used GB, total GB), disk C: (percent used, free GB), battery percent (None without a battery).
fn sys_values() -> ((u32, f32, f32), (u32, f32), Option<u32>) {
    let mut ms = MEMORYSTATUSEX { dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    let ram = unsafe { if GlobalMemoryStatusEx(&mut ms).is_ok() { let t = ms.ullTotalPhys as f32 / 1073741824.0; (ms.dwMemoryLoad, t - ms.ullAvailPhys as f32 / 1073741824.0, t) } else { (0, 0.0, 0.0) } };
    let (mut free, mut total) = (0u64, 0u64);
    let disk = unsafe { if GetDiskFreeSpaceExW(w!("C:\\"), None, Some(&mut total), Some(&mut free)).is_ok() && total > 0 { ((100 - free * 100 / total) as u32, free as f32 / 1073741824.0) } else { (0, 0.0) } };
    let mut ps = SYSTEM_POWER_STATUS::default();
    let bat = unsafe { if GetSystemPowerStatus(&mut ps).is_ok() && ps.BatteryFlag & 128 == 0 && ps.BatteryLifePercent <= 100 { Some(ps.BatteryLifePercent as u32) } else { None } };
    (ram, disk, bat)
}

/// Text with a soft shadow in the Minimal style, so it reads on any wallpaper.
struct Painter { minimal: bool }
impl Painter {
    fn text(&self, g: &mut Gfx, s: &str, r: R, size: f32, weight: u32, c: C, align: Align) {
        if self.minimal { g.text(s, R::new(r.x + 0.8, r.y + 1.4, r.w, r.h), size, weight, C(0x000000, 0.55 * c.1), align); }
        g.text(s, r, size, weight, c, align);
    }
}
