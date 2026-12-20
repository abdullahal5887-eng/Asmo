//! Everything Asmo draws: the closed pill and the open panel's tabs.
use crate::gfx::{Align, C, R};
use crate::net::{weather_label, Lyrics};
use crate::data::{self, fmt_size};
use crate::{clock_text, fmt_dur, Act, App, Tab, ACCENTS, PANEL_H, PANEL_W, WIN_W};
use std::time::Instant;

// ------------------------------------------------------------ theme: solid, or glass with a tint level
/// 0 = solid; 1, 2, 3 = glass with a clear, medium or dark tint
pub static GLASS: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);
pub fn glass() -> u8 { GLASS.load(std::sync::atomic::Ordering::Relaxed) }
/// How strongly the glass is tinted (the rest shows the blurred desktop through it).
pub fn glass_alpha() -> f32 { [1.0, 0.30, 0.48, 0.66][glass().min(3) as usize] }
fn bg() -> C { if glass() == 0 { C::rgb(0x050506) } else { C(0x0b0b10, glass_alpha()) } }
fn card() -> C { if glass() == 0 { C::rgb(0x141417) } else { C(0xffffff, 0.07) } }
fn card2() -> C { if glass() == 0 { C::rgb(0x1c1c21) } else { C(0xffffff, 0.11) } }
fn line() -> C { if glass() == 0 { C::rgb(0x26262c) } else { C(0xffffff, 0.17) } }
/// The glass sheen: light from above, fading out by the middle.
pub const SHEEN: [(f32, C); 3] = [(0.0, C(0xffffff, 0.11)), (0.45, C(0xffffff, 0.025)), (1.0, C(0xffffff, 0.0))];

const TEXT: C = C::rgb(0xf2f2f4);
const MUTED: C = C::rgb(0x8b8b95);
const DIM: C = C::rgb(0x4a4a52);

pub const TILES: [(&str, &str); 12] = [
    ("Wi-Fi", "ms-settings:network-wifi"), ("Bluetooth", "ms-settings:bluetooth"), ("Dark mode", "darkmode"), ("Night light", "ms-settings:nightlight"),
    ("Do not disturb", "ms-settings:quiethours"), ("Screenshot", "ms-screenclip:"), ("Display", "ms-settings:display"), ("Sound", "ms-settings:sound"),
    ("Task Manager", "taskmgr"), ("Calculator", "calc"), ("Files", "explorer"), ("Lock PC", "lock"),
];
const DAYS: [&str; 7] = ["Sunday", "Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday"];
const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

impl App {
    fn hit_add(&mut self, r: R, a: Act) { self.hits.push((r, a)); }
    fn hovered(&self, a: Act) -> bool { self.hover == Some(a) }

    pub fn draw(&mut self) {
        let e = self.open_t;
        let iw = self.pill_w + (PANEL_W - self.pill_w) * e;
        let ih = self.pill_h + (PANEL_H - self.pill_h) * e;
        let island = R::new((WIN_W - iw) / 2.0, 0.0, iw, ih);
        let rad = 17.0 + 13.0 * e;
        self.g.alpha = 1.0;
        self.island_now = (island, rad);
        self.g.island(island, rad, bg());
        if glass() > 0 {
            self.g.island_grad(island, rad, &SHEEN);
            self.g.island_line(island, rad, C(0xffffff, 0.16), 1.0);
        }
        if e < 0.35 {
            self.g.alpha = 1.0 - e / 0.35;
            self.draw_pill(island);
        }
        if e > 0.45 {
            self.g.alpha = ((e - 0.45) / 0.55).min(1.0);
            self.g.clip(island);
            let panel = R::new((WIN_W - PANEL_W) / 2.0, 0.0, PANEL_W, PANEL_H);
            self.draw_panel(panel);
            self.g.unclip();
            // only accept clicks once the panel is fully open
            if e < 0.98 { self.hits.clear(); }
        }
        self.g.alpha = 1.0;
    }

    // ============================================================ closed pill
    fn draw_pill(&mut self, r: R) {
        let ac = C::rgb(self.accent());
        let mid = R::new(r.x + 14.0, r.y, r.w - 28.0, r.h);
        if let Some((text, _)) = self.alert.clone() {
            match self.alert_icon.clone().and_then(|k| self.notif_icon(&k)) {
                Some(b) => self.g.bitmap(&b, R::new(r.x + 10.0, r.cy() - 11.0, 22.0, 22.0), 6.0),
                None => self.g.circle(r.x + 20.0, r.cy(), 4.0, ac),
            }
            self.g.text(&text, R::new(mid.x + 16.0, r.y, mid.w - 24.0, r.h), 13.0, 600, TEXT, Align::Center);
        } else if self.timer.running {
            icon(self, "timer", r.x + 12.0, r.cy() - 9.0, 18.0, ac);
            let t = format!("{} · {}", self.timer.mode, fmt_dur(self.timer.left as f64));
            self.g.text(&t, R::new(mid.x + 20.0, r.y, mid.w - 40.0, r.h), 13.0, 600, TEXT, Align::Center);
        } else if self.m.has() {
            let art = R::new(r.x + 10.0, r.cy() - 11.0, 22.0, 22.0);
            match self.art.clone() { Some(b) => self.g.bitmap(&b, art, 6.0), None => { self.g.rrect(art, 6.0, card2()); icon(self, "music", art.x + 4.0, art.y + 4.0, 14.0, MUTED); } }
            let t = if self.m.artist.is_empty() { self.m.title.clone() } else { format!("{} — {}", self.m.title, self.m.artist) };
            self.g.text(&t, R::new(r.x + 40.0, r.y, r.w - 80.0, r.h), 13.0, 600, TEXT, Align::Center);
            bars(self, r.right() - 30.0, r.cy(), self.m.playing, ac);
        } else {
            let t = clock_text(self.s.use24h, true);
            self.g.text(&t, mid, 13.0, 600, TEXT, Align::Center);
        }
    }

    // ============================================================ open panel
    fn draw_panel(&mut self, p: R) {
        let ac = C::rgb(self.accent());
        // tab rail
        self.g.rect(R::new(p.x + 58.0, p.y + 14.0, 1.0, p.h - 28.0), line());
        let tabs = [(Tab::Home, "home"), (Tab::Music, "music"), (Tab::Calendar, "calendar"), (Tab::Timer, "timer"), (Tab::Clipboard, "clipboard"), (Tab::Shelf, "folder"), (Tab::Notifications, "notif"), (Tab::Controls, "sliders"), (Tab::Widgets, "widgets"), (Tab::Wallpaper, "wallpaper")];
        for (i, (t, ic)) in tabs.iter().enumerate() {
            let b = R::new(p.x + 12.0, p.y + 10.0 + i as f32 * 35.0, 34.0, 34.0);
            self.rail_button(b, *t, ic, ac);
        }
        if !self.d.shelf.is_empty() {
            let bx = p.x + 12.0 + 26.0; let by = p.y + 10.0 + 5.0 * 35.0 - 2.0;
            self.g.rrect(R::new(bx - 2.0, by, 17.0, 15.0), 7.5, TEXT);
            let n = self.d.shelf.len().to_string();
            self.g.text(&n, R::new(bx - 2.0, by, 17.0, 15.0), 9.5, 700, C::rgb(0x111111), Align::Center);
        }
        let b = R::new(p.x + 12.0, p.bottom() - 46.0, 34.0, 34.0);
        self.rail_button(b, Tab::Settings, "gear", ac);
        let v = R::new(p.x + 78.0, p.y + 18.0, p.w - 98.0, p.h - 38.0);
        match self.tab {
            Tab::Home => self.view_home(v),
            Tab::Music => self.view_music(v),
            Tab::Timer => self.view_timer(v),
            Tab::Calendar => self.view_calendar(v),
            Tab::Clipboard => self.view_clipboard(v),
            Tab::Shelf => self.view_shelf(v),
            Tab::Widgets => self.view_widgets(v),
            Tab::Wallpaper => self.view_wallpaper(v),
            Tab::Notifications => self.view_notifs(v),
            Tab::Controls => self.view_controls(v),
            Tab::Settings => self.view_settings(v),
        }
    }
    fn rail_button(&mut self, b: R, t: Tab, ic: &str, ac: C) {
        let on = self.tab == t;
        if on { self.g.rrect(b, 12.0, ac); } else if self.hovered(Act::Tab(t)) { self.g.rrect(b, 12.0, card2()); }
        icon(self, ic, b.x + 8.0, b.y + 8.0, 18.0, if on { C::rgb(0x111111) } else if self.hovered(Act::Tab(t)) { TEXT } else { MUTED });
        self.hit_add(b, Act::Tab(t));
    }

    // ------------------------------------------------------------ home
    fn view_home(&mut self, v: R) {
        let gap = 10.0;
        let lw = (v.w - gap) * 0.535;
        let rw = v.w - gap - lw;
        let th = 176.0;
        let clock = R::new(v.x, v.y, lw, th);
        let wthr = R::new(v.x + lw + gap, v.y, rw, th);
        let now = R::new(v.x, v.y + th + gap, lw, v.h - th - gap);
        let focus = R::new(v.x + lw + gap, v.y + th + gap, rw, v.h - th - gap);

        // clock
        self.g.rrect(clock, 18.0, card());
        let t = clock_text(self.s.use24h, false);
        let tw = self.g.measure(&t, 46.0, 300);
        self.g.text(&t, R::new(clock.x + 16.0, clock.y + 22.0, tw + 4.0, 56.0), 46.0, 300, TEXT, Align::Left);
        if !self.s.use24h {
            let st = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
            self.g.text(if st.wHour < 12 { "AM" } else { "PM" }, R::new(clock.x + 22.0 + tw, clock.y + 42.0, 40.0, 30.0), 18.0, 400, MUTED, Align::Left);
        }
        let st = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
        let date = format!("{}, {} {}", DAYS[st.wDayOfWeek as usize % 7], MONTHS[(st.wMonth as usize + 11) % 12], st.wDay);
        self.g.text(&date, R::new(clock.x + 16.0, clock.y + 80.0, clock.w - 32.0, 20.0), 13.0, 400, MUTED, Align::Left);
        let nowk = data::now_key();
        if let Some(r) = self.d.reminders.iter().find(|r| !r.done && r.when + 1 >= nowk) {
            let (_, _, d, h, mi) = data::unkey(r.when);
            let day = if data::day_of(r.when) == data::day_of(nowk) { String::new() } else { format!("{} · ", d) };
            let t = format!("Next: {}{} {}", day, time_label(self.s.use24h, h, mi), r.text);
            self.g.text(&t, R::new(clock.x + 16.0, clock.y + 100.0, clock.w - 32.0, 18.0), 12.0, 600, C::rgb(self.accent()), Align::Left);
        }
        let sb = R::new(clock.x + 16.0, clock.bottom() - 50.0, clock.w - 32.0, 34.0);
        self.g.rrect(sb, 10.0, if self.hovered(Act::Search) { line() } else { card2() });
        icon(self, "search", sb.x + 10.0, sb.y + 9.0, 16.0, MUTED);
        self.g.text("Search the web…", R::new(sb.x + 34.0, sb.y, sb.w - 40.0, sb.h), 13.0, 400, MUTED, Align::Left);
        self.hit_add(sb, Act::Search);

        // weather
        self.g.rrect(wthr, 18.0, card());
        let w = self.weather.lock().ok().and_then(|g| g.clone());
        if self.s.lat.is_none() {
            self.g.text("Weather", R::new(wthr.x + 16.0, wthr.y + 14.0, 200.0, 20.0), 13.0, 400, MUTED, Align::Left);
            let b = R::new(wthr.x + 16.0, wthr.y + 50.0, 150.0, 32.0);
            self.g.rrect(b, 10.0, if self.hovered(Act::City) { line() } else { card2() });
            self.g.text("Set your city", b, 13.0, 600, TEXT, Align::Center);
            self.hit_add(b, Act::City);
        } else if let Some(w) = w {
            self.g.text(&self.s.city.clone(), R::new(wthr.x + 16.0, wthr.y + 12.0, wthr.w - 32.0, 20.0), 13.0, 400, MUTED, Align::Left);
            weather_icon(self, w.code, wthr.x + 18.0, wthr.y + 40.0, 44.0);
            self.g.text(&format!("{}°", w.temp.round()), R::new(wthr.x + 74.0, wthr.y + 34.0, 120.0, 40.0), 34.0, 300, TEXT, Align::Left);
            let lab = format!("{} · H {}° L {}°", weather_label(w.code), w.hi.round(), w.lo.round());
            self.g.text(&lab, R::new(wthr.x + 76.0, wthr.y + 74.0, wthr.w - 90.0, 18.0), 12.0, 400, MUTED, Align::Left);
            let n = w.hours.len().max(1) as f32;
            let cw = (wthr.w - 32.0) / n;
            for (i, (hour, code, temp)) in w.hours.iter().enumerate() {
                let x = wthr.x + 16.0 + i as f32 * cw;
                let label = if self.s.use24h { format!("{:02}", hour) } else { format!("{}{}", if hour % 12 == 0 { 12 } else { hour % 12 }, if *hour < 12 { "a" } else { "p" }) };
                self.g.text(&label, R::new(x, wthr.y + 104.0, cw, 16.0), 11.0, 400, MUTED, Align::Center);
                weather_icon(self, *code, x + cw / 2.0 - 9.0, wthr.y + 122.0, 18.0);
                self.g.text(&format!("{}°", temp.round()), R::new(x, wthr.y + 144.0, cw, 16.0), 11.0, 400, MUTED, Align::Center);
            }
        } else {
            self.g.text(&self.s.city.clone(), R::new(wthr.x + 16.0, wthr.y + 12.0, wthr.w - 32.0, 20.0), 13.0, 400, MUTED, Align::Left);
            self.g.text("Loading weather…", R::new(wthr.x + 16.0, wthr.y + 50.0, wthr.w - 32.0, 20.0), 12.0, 400, MUTED, Align::Left);
        }

        // now playing
        self.g.rrect(now, 18.0, card());
        let art = R::new(now.x + 16.0, now.cy() - 32.0, 64.0, 64.0);
        match self.art.clone() { Some(b) if self.m.has() => self.g.bitmap(&b, art, 14.0), _ => { self.g.rrect(art, 14.0, card2()); icon(self, "music", art.x + 21.0, art.y + 21.0, 22.0, MUTED); } }
        let tx = art.right() + 12.0;
        let tw = now.right() - tx - 14.0;
        if self.m.has() {
            self.g.text(&self.m.title.clone(), R::new(tx, art.y - 2.0, tw, 20.0), 14.0, 600, TEXT, Align::Left);
            self.g.text(&self.m.artist.clone(), R::new(tx, art.y + 18.0, tw, 18.0), 13.0, 400, MUTED, Align::Left);
            for (i, name) in ["prev", if self.m.playing { "pause" } else { "play" }, "next"].iter().enumerate() {
                let b = R::new(tx + i as f32 * 36.0, art.y + 40.0, 30.0, 30.0);
                let a = Act::Media(i as u8);
                self.g.circle(b.cx(), b.cy(), 15.0, if self.hovered(a) { line() } else { card2() });
                icon(self, name, b.x + 8.0, b.y + 8.0, 14.0, TEXT);
                self.hit_add(b, a);
            }
        } else {
            self.g.text("Nothing playing", R::new(tx, art.y + 10.0, tw, 20.0), 14.0, 600, TEXT, Align::Left);
            self.g.text("Music from any app shows here", R::new(tx, art.y + 32.0, tw, 18.0), 13.0, 400, MUTED, Align::Left);
        }

        // focus
        self.g.rrect(focus, 18.0, card());
        self.g.text("FOCUS", R::new(focus.x + 16.0, focus.y + 12.0, 120.0, 16.0), 11.0, 600, MUTED, Align::Left);
        let ac = C::rgb(self.accent());
        let cx = focus.x + 60.0; let cy = focus.cy() + 10.0;
        self.g.ring(cx, cy, 34.0, card2(), 6.0);
        let frac = if self.timer.total > 0 { self.timer.left as f32 / self.timer.total as f32 } else { 0.0 };
        self.g.arc(cx, cy, 34.0, 0.0, 360.0 * frac, ac, 6.0);
        self.g.text(&fmt_dur(self.timer.left as f64), R::new(cx - 34.0, cy - 12.0, 68.0, 24.0), 15.0, 600, TEXT, Align::Center);
        let b = R::new(focus.x + 112.0, cy - 17.0, focus.w - 128.0, 34.0);
        self.g.rrect(b, 10.0, if self.timer.running { card2() } else { ac });
        self.g.text(if self.timer.running { "Pause" } else if self.timer.left < self.timer.total { "Resume" } else { "Start" }, b, 13.0, 600, if self.timer.running { TEXT } else { C::rgb(0x111111) }, Align::Center);
        self.hit_add(b, Act::TimerStart);
    }

    // ------------------------------------------------------------ music
    fn view_music(&mut self, v: R) {
        let ac = C::rgb(self.accent());
        let lw = 250.0;
        let art = R::new(v.x + (lw - 150.0) / 2.0, v.y, 150.0, 150.0);
        match self.art.clone() { Some(b) if self.m.has() => self.g.bitmap(&b, art, 20.0), _ => { self.g.rrect(art, 20.0, card2()); icon(self, "music", art.x + 55.0, art.y + 55.0, 40.0, MUTED); } }
        let (title, sub) = if self.m.has() {
            let sub = [self.m.artist.as_str(), self.m.album.as_str()].iter().filter(|s| !s.is_empty()).cloned().collect::<Vec<_>>().join(" · ");
            (self.m.title.clone(), sub)
        } else { ("Nothing playing".into(), "Play something in Spotify, a browser or any player".into()) };
        self.g.text(&title, R::new(v.x, art.bottom() + 10.0, lw, 22.0), 16.0, 600, TEXT, Align::Center);
        self.g.text(&sub, R::new(v.x, art.bottom() + 32.0, lw, 18.0), 12.5, 400, MUTED, Align::Center);
        // progress
        let pos = self.m.pos_now();
        let dur = self.m.duration;
        let py = art.bottom() + 62.0;
        self.g.text(&fmt_dur(pos), R::new(v.x, py, 34.0, 14.0), 11.0, 400, MUTED, Align::Left);
        self.g.text(&fmt_dur(dur), R::new(v.x + lw - 34.0, py, 34.0, 14.0), 11.0, 400, MUTED, Align::Right);
        let bar = R::new(v.x + 40.0, py + 4.5, lw - 80.0, 5.0);
        self.g.rrect(bar, 2.5, card2());
        if dur > 0.0 { self.g.rrect(R::new(bar.x, bar.y, bar.w * (pos / dur).min(1.0) as f32, bar.h), 2.5, ac); }
        self.hit_add(R::new(bar.x, bar.y - 8.0, bar.w, bar.h + 16.0), Act::Seek);
        // controls
        let cy = py + 46.0;
        let cx = v.x + lw / 2.0;
        for (i, (dx, rr, name)) in [(-56.0, 20.0, "prev"), (0.0, 26.0, if self.m.playing { "pause" } else { "play" }), (56.0, 20.0, "next")].iter().enumerate() {
            let a = Act::Media(i as u8);
            let main = i == 1;
            self.g.circle(cx + dx, cy, *rr, if main { TEXT } else if self.hovered(a) { line() } else { card2() });
            let s = if main { 20.0 } else { 16.0 };
            icon(self, name, cx + dx - s / 2.0, cy - s / 2.0, s, if main { C::rgb(0x111111) } else { TEXT });
            self.hit_add(R::new(cx + dx - rr, cy - rr, rr * 2.0, rr * 2.0), a);
        }
        // lyrics
        let lr = R::new(v.x + lw + 22.0, v.y, v.w - lw - 22.0, v.h);
        self.hit_add(lr, Act::Lyrics);
        if !self.s.lyrics { self.g.text("Lyrics are turned off in Settings.", R::new(lr.x, lr.y + 40.0, lr.w, 20.0), 13.0, 400, MUTED, Align::Left); return; }
        if !self.m.has() { self.g.text("Lyrics appear here while a song plays.", R::new(lr.x, lr.y + 40.0, lr.w, 20.0), 13.0, 400, MUTED, Align::Left); return; }
        let (key, lyr) = self.lyrics.lock().map(|g| g.clone()).unwrap_or((String::new(), Lyrics::None));
        if key == "loading" || key != self.m.key() {
            self.g.text("Looking for lyrics…", R::new(lr.x, lr.y + 40.0, lr.w, 20.0), 13.0, 400, MUTED, Align::Left);
            return;
        }
        let manual = self.lyr_manual_until.map(|t| t.elapsed().as_secs() < 4).unwrap_or(false);
        self.g.clip(lr);
        match lyr {
            Lyrics::None => self.g.text("No lyrics found for this song.", R::new(lr.x, lr.y + 40.0, lr.w, 20.0), 13.0, 400, MUTED, Align::Left),
            Lyrics::Plain(lines) => {
                let lh = 22.0;
                if !manual && self.lyr_manual_until.is_none() { self.lyr_offset = 0.0; }
                self.lyr_offset = self.lyr_offset.clamp(0.0, (lines.len() as f32 * lh - lr.h + 40.0).max(0.0));
                for (i, l) in lines.iter().enumerate() {
                    let y = lr.y + 10.0 + i as f32 * lh - self.lyr_offset;
                    if y < lr.y - lh || y > lr.bottom() { continue; }
                    self.g.text(l, R::new(lr.x, y, lr.w, lh), 14.0, 500, C::rgb(0xb9b9c2), Align::Left);
                }
            }
            Lyrics::Synced(lines) => {
                let mut cur: i32 = -1;
                for (i, (t, _)) in lines.iter().enumerate() { if *t <= pos + 0.3 { cur = i as i32; } else { break; } }
                // line heights (long lines wrap)
                let size = 18.0;
                if self.lyr_heights.0 != key || (self.lyr_heights.1 - lr.w).abs() > 0.5 || self.lyr_heights.2.len() != lines.len() {
                    let hs: Vec<f32> = lines.iter().map(|(_, t)| self.g.measure_wrap(t, lr.w - 10.0, size, 600) + 10.0).collect();
                    self.lyr_heights = (key.clone(), lr.w, hs);
                }
                let heights = self.lyr_heights.2.clone();
                let mut tops = Vec::with_capacity(heights.len());
                let mut acc = 0.0;
                for h in &heights { tops.push(acc); acc += h; }
                if !manual {
                    let c = cur.max(0) as usize;
                    let target = tops.get(c).copied().unwrap_or(0.0) + heights.get(c).copied().unwrap_or(0.0) / 2.0 - lr.h / 2.0;
                    self.lyr_offset += (target - self.lyr_offset) * 0.35;
                }
                for (i, (_, t)) in lines.iter().enumerate() {
                    let y = lr.y + tops[i] - self.lyr_offset;
                    if y + heights[i] < lr.y || y > lr.bottom() { continue; }
                    // fade out towards the top and bottom edges
                    let mid = y + heights[i] / 2.0 - lr.y;
                    let edge = (mid.min(lr.h - mid) / 50.0).clamp(0.0, 1.0);
                    let col = if i as i32 == cur { TEXT } else if (i as i32) < cur { C::rgb(0x6c6c75) } else { DIM };
                    self.g.text_wrap(t, R::new(lr.x, y, lr.w - 10.0, heights[i]), size, 600, col.a(edge), Align::Left);
                }
            }
        }
        self.g.unclip();
    }

    // ------------------------------------------------------------ timer
    fn view_timer(&mut self, v: R) {
        let ac = C::rgb(self.accent());
        let cx = v.x + 124.0; let cy = v.cy();
        self.g.ring(cx, cy, 100.0, card2(), 7.0);
        let frac = if self.timer.total > 0 { self.timer.left as f32 / self.timer.total as f32 } else { 0.0 };
        self.g.arc(cx, cy, 100.0, 0.0, 360.0 * frac, ac, 7.0);
        self.g.text(&fmt_dur(self.timer.left as f64), R::new(cx - 90.0, cy - 34.0, 180.0, 52.0), 44.0, 300, TEXT, Align::Center);
        let sub = format!("{}{}", self.timer.mode, if self.timer.running { "" } else { " · paused" });
        self.g.text(&sub, R::new(cx - 90.0, cy + 18.0, 180.0, 20.0), 13.0, 400, MUTED, Align::Center);

        let sx = v.x + 270.0;
        let names = ["Focus 25", "Focus 50", "Break 5", "Break 15"];
        for (i, n) in names.iter().enumerate() {
            let b = R::new(sx + (i % 2) as f32 * 116.0, v.y + 70.0 + (i / 2) as f32 * 42.0, 110.0, 36.0);
            self.g.rrect(b, 10.0, if self.hovered(Act::Preset(i)) { line() } else { card2() });
            if self.timer.preset == i { self.g.rrect_line(b.inset(1.0), 9.0, ac, 2.0); }
            self.g.text(n, b, 13.0, 500, TEXT, Align::Center);
            self.hit_add(b, Act::Preset(i));
        }
        // custom length
        let y = v.y + 166.0;
        let minus = R::new(sx, y, 36.0, 36.0);
        let plus = R::new(sx + 112.0, y, 36.0, 36.0);
        for (b, a, t) in [(minus, Act::TimerMinus, "−"), (plus, Act::TimerPlus, "+")] {
            self.g.rrect(b, 10.0, if self.hovered(a) { line() } else { card2() });
            self.g.text(t, b, 18.0, 500, TEXT, Align::Center);
            self.hit_add(b, a);
        }
        self.g.text(&format!("{} min", self.timer.custom), R::new(sx + 36.0, y, 76.0, 36.0), 14.0, 600, TEXT, Align::Center);
        let set = R::new(sx + 156.0, y, 70.0, 36.0);
        self.g.rrect(set, 10.0, if self.hovered(Act::TimerSet) { line() } else { card2() });
        if self.timer.preset == 99 { self.g.rrect_line(set.inset(1.0), 9.0, ac, 2.0); }
        self.g.text("Set", set, 13.0, 500, TEXT, Align::Center);
        self.hit_add(set, Act::TimerSet);
        // start / reset
        let st = R::new(sx, y + 52.0, 110.0, 40.0);
        let rs = R::new(sx + 116.0, y + 52.0, 110.0, 40.0);
        self.g.rrect(st, 10.0, ac);
        self.g.text(if self.timer.running { "Pause" } else if self.timer.left < self.timer.total { "Resume" } else { "Start" }, st, 14.0, 600, C::rgb(0x111111), Align::Center);
        self.hit_add(st, Act::TimerStart);
        self.g.rrect(rs, 10.0, if self.hovered(Act::TimerReset) { line() } else { card2() });
        self.g.text("Reset", rs, 14.0, 500, TEXT, Align::Center);
        self.hit_add(rs, Act::TimerReset);
        if self.timer.sessions > 0 {
            let s = format!("{} focus session{} done", self.timer.sessions, if self.timer.sessions > 1 { "s" } else { "" });
            self.g.text(&s, R::new(sx, y + 104.0, 240.0, 18.0), 12.0, 400, MUTED, Align::Left);
        }
    }

    // ------------------------------------------------------------ quick settings
    fn view_controls(&mut self, v: R) {
        let ac = C::rgb(self.accent());
        let vcard = R::new(v.x, v.y, v.w, 64.0);
        self.g.rrect(vcard, 18.0, card());
        let mb = R::new(vcard.x + 14.0, vcard.y + 12.0, 40.0, 40.0);
        self.g.rrect(mb, 12.0, if self.hovered(Act::Mute) { line() } else { card2() });
        let (vol, muted) = self.vol.unwrap_or((0.0, false));
        icon(self, if muted { "mute" } else { "volume" }, mb.x + 10.0, mb.y + 10.0, 20.0, TEXT);
        self.hit_add(mb, Act::Mute);
        let sl = R::new(mb.right() + 18.0, vcard.cy() - 3.0, vcard.w - 150.0, 6.0);
        self.g.rrect(sl, 3.0, card2());
        self.g.rrect(R::new(sl.x, sl.y, sl.w * vol, sl.h), 3.0, ac);
        self.g.circle(sl.x + sl.w * vol, sl.cy(), 8.0, ac);
        self.hit_add(R::new(sl.x - 8.0, sl.y - 14.0, sl.w + 16.0, sl.h + 28.0), Act::Volume);
        let label = if self.vol.is_none() { "--".to_string() } else if muted { "Muted".into() } else { format!("{}%", (vol * 100.0).round()) };
        self.g.text(&label, R::new(vcard.right() - 66.0, vcard.y, 52.0, vcard.h), 13.0, 400, MUTED, Align::Right);

        let tw = (v.w - 24.0) / 4.0;
        let icons = ["wifi", "bluetooth", "moon", "sun", "bell", "screenshot", "display", "volume", "activity", "calc", "folder", "lock"];
        for (i, (name, _)) in TILES.iter().enumerate() {
            let b = R::new(v.x + (i % 4) as f32 * (tw + 8.0), vcard.bottom() + 10.0 + (i / 4) as f32 * 90.0, tw, 82.0);
            let a = Act::Tile(i);
            self.g.rrect(b, 16.0, if self.hovered(a) { card2() } else { card() });
            icon(self, icons[i], b.cx() - 11.0, b.y + 16.0, 22.0, ac);
            self.g.text(name, R::new(b.x + 4.0, b.y + 48.0, b.w - 8.0, 20.0), 12.0, 400, TEXT, Align::Center);
            self.hit_add(b, a);
        }
    }

    // ------------------------------------------------------------ settings
    fn view_settings(&mut self, v: R) {
        let ac = C::rgb(self.accent());
        self.g.text("SETTINGS", R::new(v.x, v.y, 200.0, 16.0), 11.0, 600, MUTED, Align::Left);
        let mut y = v.y + 28.0;
        self.g.text("City", R::new(v.x, y, 60.0, 20.0), 13.0, 400, TEXT, Align::Left);
        let city = if self.s.city.is_empty() { "Not set".to_string() } else { self.s.city.clone() };
        self.g.text(&city, R::new(v.x + 44.0, y, 160.0, 20.0), 13.0, 400, MUTED, Align::Left);
        let b = R::new(v.x + 210.0, y - 6.0, 80.0, 30.0);
        self.g.rrect(b, 9.0, if self.hovered(Act::City) { line() } else { card2() });
        self.g.text("Change…", b, 12.5, 500, TEXT, Align::Center);
        self.hit_add(b, Act::City);
        y += 40.0;
        let toggles = [(0u8, "24-hour clock", self.s.use24h), (1, "Lyrics (from lrclib.net)", self.s.lyrics), (2, "Hide in full screen", self.s.hide_fullscreen), (3, "Start with Windows", self.autostart), (4, "Phone transfer (Wi-Fi)", self.s.phone)];
        let top = y;
        for (id, label, on) in toggles {
            let row = R::new(v.x, y, 290.0, 30.0);
            let a = Act::Toggle(id);
            if self.hovered(a) { self.g.rrect(R::new(row.x - 6.0, row.y, row.w + 12.0, row.h), 8.0, card()); }
            let sw = R::new(row.x, row.cy() - 10.0, 36.0, 20.0);
            self.g.rrect(sw, 10.0, if on { ac } else { card2() });
            self.g.circle(if on { sw.right() - 10.0 } else { sw.x + 10.0 }, sw.cy(), 7.0, if on { C::rgb(0x111111) } else { MUTED });
            self.g.text(label, R::new(row.x + 48.0, row.y, row.w - 48.0, row.h), 13.0, 400, TEXT, Align::Left);
            self.hit_add(row, a);
            y += 34.0;
        }
        // the dock, in the right-hand column
        let dx = v.x + 318.0;
        let mut dy = top - 40.0;
        self.g.text("DOCK", R::new(dx, dy + 4.0, 200.0, 16.0), 11.0, 600, MUTED, Align::Left);
        dy += 32.0;
        let dock_rows = [(0u8, "Show the dock", self.s.dock), (1, "Hide the Windows taskbar", self.s.hide_taskbar), (2, "Grow icons under the mouse", self.s.dock_magnify), (3, "Keep windows above the dock", self.s.dock_reserve)];
        for (id, label, on) in dock_rows {
            let row = R::new(dx, dy, v.right() - dx, 30.0);
            let a = Act::DockToggle(id);
            let enabled = id == 0 || self.s.dock;
            if self.hovered(a) && enabled { self.g.rrect(R::new(row.x - 6.0, row.y, row.w + 12.0, row.h), 8.0, card()); }
            let sw = R::new(row.x, row.cy() - 10.0, 36.0, 20.0);
            let k = if enabled { 1.0 } else { 0.4 };
            self.g.rrect(sw, 10.0, if on { ac.a(k) } else { card2() });
            self.g.circle(if on { sw.right() - 10.0 } else { sw.x + 10.0 }, sw.cy(), 7.0, if on { C::rgb(0x111111) } else { MUTED.a(k) });
            self.g.text(label, R::new(row.x + 48.0, row.y, row.w - 48.0, row.h), 13.0, 400, TEXT.a(k), Align::Left);
            if enabled { self.hit_add(row, a); }
            dy += 34.0;
        }
        self.g.text("Icon size", R::new(dx, dy + 4.0, 100.0, 20.0), 13.0, 400, if self.s.dock { TEXT } else { DIM }, Align::Left);
        for (i, (n, label)) in [(40u32, "S"), (48, "M"), (56, "L"), (64, "XL")].iter().enumerate() {
            let b = R::new(dx + 80.0 + i as f32 * 48.0, dy, 42.0, 28.0);
            let a = Act::DockSize(*n);
            self.g.rrect(b, 8.0, if self.hovered(a) { line() } else { card2() });
            if self.s.dock_size == *n { self.g.rrect_line(b.inset(1.0), 7.0, ac, 2.0); }
            self.g.text(label, b, 12.0, 600, TEXT, Align::Center);
            if self.s.dock { self.hit_add(b, a); }
        }
        dy += 44.0;
        self.g.text("LOOK", R::new(dx, dy, 200.0, 16.0), 11.0, 600, MUTED, Align::Left);
        dy += 22.0;
        for (i, label) in ["Solid", "Glass"].iter().enumerate() {
            let b = R::new(dx + i as f32 * 84.0, dy, 78.0, 28.0);
            let a = Act::Look(i == 1);
            self.g.rrect(b, 8.0, if self.hovered(a) { line() } else { card2() });
            if (self.s.glass) == (i == 1) { self.g.rrect_line(b.inset(1.0), 7.0, ac, 2.0); }
            self.g.text(label, b, 12.0, 600, TEXT, Align::Center);
            self.hit_add(b, a);
        }
        if self.s.glass {
            dy += 36.0;
            self.g.text("Tint", R::new(dx, dy + 4.0, 60.0, 20.0), 13.0, 400, TEXT, Align::Left);
            for (i, label) in ["Clear", "Medium", "Dark"].iter().enumerate() {
                let b = R::new(dx + 44.0 + i as f32 * 74.0, dy, 68.0, 28.0);
                let a = Act::Tint(i as u8);
                self.g.rrect(b, 8.0, if self.hovered(a) { line() } else { card2() });
                if self.s.glass_tint == i as u8 { self.g.rrect_line(b.inset(1.0), 7.0, ac, 2.0); }
                self.g.text(label, b, 12.0, 600, TEXT, Align::Center);
                self.hit_add(b, a);
            }
        }
        y += 4.0;
        self.g.text("Accent colour", R::new(v.x, y, 200.0, 20.0), 13.0, 400, TEXT, Align::Left);
        y += 28.0;
        for (i, c) in ACCENTS.iter().enumerate() {
            let x = v.x + 13.0 + i as f32 * 36.0;
            if i == self.s.accent { self.g.ring(x, y + 13.0, 16.0, TEXT, 2.0); }
            self.g.circle(x, y + 13.0, 13.0, C::rgb(*c));
            self.hit_add(R::new(x - 14.0, y - 1.0, 28.0, 28.0), Act::Accent(i));
        }
        let about = format!("Asmo 2.7 (native) · using {:.1} MB of memory · right-click the tray icon to quit", self.mem_mb);
        self.g.text(&about, R::new(v.x, v.bottom() - 20.0, v.w, 18.0), 12.0, 400, MUTED, Align::Left);
    }
}

impl App {
    // ------------------------------------------------------------ calendar
    fn view_calendar(&mut self, v: R) {
        let ac = C::rgb(self.accent());
        if self.cal_sel.0 == 0 { let (y, m, d, _, _) = data::now(); self.cal_sel = (y, m, d); self.cal_month = (y, m); }
        let (cy, cm) = self.cal_month;
        let cal = R::new(v.x, v.y, 280.0, v.h);
        let prev = R::new(cal.x, cal.y, 30.0, 30.0);
        let next = R::new(cal.right() - 30.0, cal.y, 30.0, 30.0);
        for (b, a, t) in [(prev, Act::CalPrev, "‹"), (next, Act::CalNext, "›")] {
            self.g.rrect(b, 9.0, if self.hovered(a) { line() } else { card2() });
            self.g.text(t, R::new(b.x, b.y - 2.0, b.w, b.h), 20.0, 400, TEXT, Align::Center);
            self.hit_add(b, a);
        }
        self.g.text(&format!("{} {}", MONTHS[(cm as usize + 11) % 12], cy), R::new(cal.x + 34.0, cal.y, cal.w - 68.0, 30.0), 14.0, 600, TEXT, Align::Center);
        let wk = 26.0;
        let cw = (cal.w - wk) / 7.0;
        self.g.text("Wk", R::new(cal.x, cal.y + 40.0, wk, 18.0), 10.5, 700, ac.a(0.8), Align::Center);
        for (i, d) in ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"].iter().enumerate() {
            self.g.text(d, R::new(cal.x + wk + i as f32 * cw, cal.y + 40.0, cw, 18.0), 11.0, 400, MUTED, Align::Center);
        }
        let (ty, tm, td, _, _) = data::now();
        let first_wd = (data::weekday(cy, cm, 1) + 6) % 7; // Monday first
        let (sy, sm, sd) = data::add_days(cy, cm, 1, -(first_wd as i32));
        let with_rem: std::collections::HashSet<u64> = self.d.reminders.iter().map(|r| data::day_of(r.when)).collect();
        for i in 0..42 {
            let (y, m, d) = data::add_days(sy, sm, sd, i);
            if i % 7 == 0 { self.g.text(&data::iso_week(y, m, d).to_string(), R::new(cal.x, cal.y + 62.0 + (i / 7) as f32 * 38.0, wk, 34.0), 10.5, 600, ac.a(0.8), Align::Center); }
            let b = R::new(cal.x + wk + (i % 7) as f32 * cw + 2.0, cal.y + 62.0 + (i / 7) as f32 * 38.0, cw - 4.0, 34.0);
            let sel = (y, m, d) == self.cal_sel;
            let today = (y, m, d) == (ty, tm, td);
            let a = Act::CalDay(y, m, d);
            if sel { self.g.rrect(b, 10.0, ac); } else if self.hovered(a) { self.g.rrect(b, 10.0, card2()); }
            let col = if sel { C::rgb(0x111111) } else if today { ac } else if m != cm { DIM } else { TEXT };
            self.g.text(&d.to_string(), b, 13.0, if sel || today { 700 } else { 400 }, col, Align::Center);
            if with_rem.contains(&(data::key(y, m, d, 0, 0) / 10_000)) { self.g.circle(b.cx(), b.bottom() - 5.0, 2.0, col.a(0.8)); }
            self.hit_add(b, a);
        }
        // the chosen day
        let day = R::new(cal.right() + 18.0, v.y, v.right() - cal.right() - 18.0, v.h);
        let (y, m, d) = self.cal_sel;
        let title = if (y, m, d) == (ty, tm, td) { "TODAY".to_string() } else { format!("{} {} {}", DAYS[data::weekday(y, m, d) as usize].to_uppercase(), d, MONTHS[(m as usize + 11) % 12].to_uppercase()) };
        self.g.text(&title, R::new(day.x, day.y, day.w, 18.0), 11.0, 600, MUTED, Align::Left);
        let items: Vec<data::Reminder> = self.d.reminders.iter().filter(|r| data::day_of(r.when) == data::key(y, m, d, 0, 0) / 10_000).cloned().collect();
        let mut ry = day.y + 28.0;
        if items.is_empty() { self.g.text("No reminders on this day.", R::new(day.x, ry, day.w, 20.0), 13.0, 400, MUTED, Align::Left); }
        for r in items.iter().take(7) {
            let row = R::new(day.x, ry, day.w, 38.0);
            self.g.rrect(row, 12.0, card2());
            let tick = R::new(row.x + 8.0, row.y + 9.0, 20.0, 20.0);
            if r.done { self.g.circle(tick.cx(), tick.cy(), 9.0, ac); } else { self.g.ring(tick.cx(), tick.cy(), 8.0, MUTED, 2.0); }
            self.hit_add(tick, Act::RemToggle(r.id));
            let (_, _, _, h, mi) = data::unkey(r.when);
            let tl = time_label(self.s.use24h, h, mi);
            self.g.text(&tl, R::new(row.x + 36.0, row.y, 70.0, row.h), 13.0, 600, ac, Align::Left);
            self.g.text(&r.text, R::new(row.x + 106.0, row.y, row.w - 140.0, row.h), 13.0, 400, if r.done { MUTED } else { TEXT }, Align::Left);
            let x = R::new(row.right() - 30.0, row.y + 8.0, 22.0, 22.0);
            if self.hovered(Act::RemDel(r.id)) { self.g.rrect(x, 6.0, line()); }
            self.g.text("✕", x, 11.0, 400, MUTED, Align::Center);
            self.hit_add(x, Act::RemDel(r.id));
            ry += 44.0;
        }
        let add = R::new(day.x, day.bottom() - 40.0, day.w, 40.0);
        self.g.rrect(add, 12.0, if self.hovered(Act::RemAdd) { C::rgb(self.accent()).a(0.85) } else { ac });
        self.g.text("+  Add a reminder", add, 14.0, 600, C::rgb(0x111111), Align::Center);
        self.hit_add(add, Act::RemAdd);
    }

    // ------------------------------------------------------------ clipboard history
    fn view_clipboard(&mut self, v: R) {
        self.g.text("CLIPBOARD HISTORY", R::new(v.x, v.y, 300.0, 24.0), 11.0, 600, MUTED, Align::Left);
        let clear = R::new(v.right() - 64.0, v.y - 2.0, 64.0, 26.0);
        self.g.rrect(clear, 8.0, if self.hovered(Act::ClipClear) { line() } else { card2() });
        self.g.text("Clear", clear, 12.0, 500, TEXT, Align::Center);
        self.hit_add(clear, Act::ClipClear);
        let list = R::new(v.x, v.y + 34.0, v.w, v.h - 34.0);
        self.hit_add(list, Act::ClipList);
        if self.d.clipboard.is_empty() {
            self.g.text("Copy some text and it shows up here. Click an item to copy it again.", R::new(list.x, list.y + 6.0, list.w, 20.0), 13.0, 400, MUTED, Align::Left);
            return;
        }
        let rh = 56.0;
        let max = (self.d.clipboard.len() as f32 * (rh + 6.0) - list.h).max(0.0);
        self.clip_scroll = self.clip_scroll.min(max);
        let flash = self.flash.and_then(|(id, t)| if t.elapsed().as_millis() < 700 { Some(id) } else { None });
        let now = crate::media::now_ms();
        self.g.clip(list);
        let clips = self.d.clipboard.clone();
        for (i, c) in clips.iter().enumerate() {
            let row = R::new(list.x, list.y + i as f32 * (rh + 6.0) - self.clip_scroll, list.w - 6.0, rh);
            if row.bottom() < list.y || row.y > list.bottom() { continue; }
            let a = Act::ClipCopy(c.id);
            let vis = clamp_y(row, list);
            self.g.rrect(row, 12.0, if self.hovered(a) { line() } else { card2() });
            if flash == Some(c.id) { self.g.rrect_line(row.inset(1.0), 11.0, C::rgb(self.accent()), 2.0); }
            let one: String = c.text.chars().take(400).map(|ch| if ch == '\n' || ch == '\r' || ch == '\t' { ' ' } else { ch }).collect();
            self.g.clip(R::new(row.x + 12.0, row.y + 6.0, row.w - 90.0, rh - 12.0));
            self.g.text_wrap(&one, R::new(row.x + 12.0, row.y + 7.0, row.w - 90.0, rh - 12.0), 12.5, 400, TEXT, Align::Left);
            self.g.unclip();
            let secs = ((now - c.time) / 1000).max(0);
            let ago = if secs < 60 { "now".to_string() } else if secs < 3600 { format!("{}m", secs / 60) } else if secs < 86400 { format!("{}h", secs / 3600) } else { format!("{}d", secs / 86400) };
            self.g.text(&ago, R::new(row.right() - 74.0, row.y, 36.0, rh), 11.0, 400, MUTED, Align::Right);
            self.hit_add(vis, a);
            let x = R::new(row.right() - 32.0, row.y + 17.0, 22.0, 22.0);
            if self.hovered(Act::ClipDel(c.id)) { self.g.rrect(x, 6.0, card()); }
            self.g.text("✕", x, 11.0, 400, MUTED, Align::Center);
            self.hit_add(clamp_y(x, list), Act::ClipDel(c.id));
        }
        self.g.unclip();
    }

    // ------------------------------------------------------------ shelf + phone
    fn view_shelf(&mut self, v: R) {
        let ac = C::rgb(self.accent());
        if self.s.phone && self.phone.running && self.qr.is_none() { self.refresh_qr(); }
        let pw = 210.0;
        let main = R::new(v.x, v.y, v.w - pw - 14.0, v.h);
        self.g.text("SHELF", R::new(main.x, main.y, 120.0, 24.0), 11.0, 600, MUTED, Align::Left);
        let clear = R::new(main.right() - 60.0, main.y - 2.0, 60.0, 26.0);
        self.g.rrect(clear, 8.0, if self.hovered(Act::ShelfClear) { line() } else { card2() });
        self.g.text("Clear", clear, 12.0, 500, TEXT, Align::Center);
        self.hit_add(clear, Act::ShelfClear);
        let area = R::new(main.x, main.y + 34.0, main.w, main.h - 34.0);
        self.g.rrect_line(area.inset(1.0), 16.0, line(), 2.0);
        self.hit_add(area, Act::ShelfList);
        if self.d.shelf.is_empty() {
            self.g.text("Drag files onto Asmo to keep them handy.", R::new(area.x, area.cy() - 20.0, area.w, 20.0), 13.0, 400, MUTED, Align::Center);
            self.g.text("Drag them back out to any app.", R::new(area.x, area.cy(), area.w, 20.0), 13.0, 400, MUTED, Align::Center);
        } else {
            let inner = area.inset(10.0);
            let cols = ((inner.w + 8.0) / 100.0).floor().max(1.0) as usize;
            let tw = (inner.w - (cols as f32 - 1.0) * 8.0) / cols as f32;
            let th = 92.0;
            let rows = (self.d.shelf.len() + cols - 1) / cols;
            let max = (rows as f32 * (th + 8.0) - inner.h).max(0.0);
            self.shelf_scroll = self.shelf_scroll.min(max);
            self.g.clip(inner);
            let items = self.d.shelf.clone();
            for (i, f) in items.iter().enumerate() {
                let t = R::new(inner.x + (i % cols) as f32 * (tw + 8.0), inner.y + (i / cols) as f32 * (th + 8.0) - self.shelf_scroll, tw, th);
                if t.bottom() < inner.y || t.y > inner.bottom() { continue; }
                let a = Act::ShelfOpen(f.id);
                self.g.rrect(t, 12.0, if self.hovered(a) || self.hovered(Act::ShelfDel(f.id)) { line() } else { card2() });
                match self.file_bitmap(&f.path) {
                    Some(b) => self.g.bitmap(&b, R::new(t.cx() - 16.0, t.y + 12.0, 32.0, 32.0), 0.0),
                    None => icon(self, "folder", t.cx() - 14.0, t.y + 14.0, 28.0, MUTED),
                }
                self.g.text(&f.name, R::new(t.x + 6.0, t.y + 50.0, t.w - 12.0, 18.0), 11.5, 500, TEXT, Align::Center);
                let sub = if f.dir { "Folder".to_string() } else { f.size.map(fmt_size).unwrap_or_default() };
                self.g.text(&sub, R::new(t.x + 6.0, t.y + 68.0, t.w - 12.0, 14.0), 10.5, 400, MUTED, Align::Center);
                self.hit_add(clamp_y(t, inner), a);
                if self.hovered(a) || self.hovered(Act::ShelfDel(f.id)) {
                    let x = R::new(t.right() - 24.0, t.y + 4.0, 20.0, 20.0);
                    self.g.circle(x.cx(), x.cy(), 10.0, if self.hovered(Act::ShelfDel(f.id)) { C::rgb(0xe5484d) } else { card() });
                    self.g.text("✕", x, 10.0, 600, TEXT, Align::Center);
                    self.hit_add(clamp_y(x, inner), Act::ShelfDel(f.id));
                }
            }
            self.g.unclip();
            self.g.text("Click to open · drag out to use it in another app", R::new(area.x, area.bottom() + 2.0, area.w, 0.0), 10.0, 400, MUTED, Align::Center);
        }
        // phone
        let pc = R::new(v.right() - pw, v.y, pw, v.h);
        self.g.rrect(pc, 18.0, card());
        self.g.text("PHONE", R::new(pc.x + 14.0, pc.y + 12.0, 100.0, 16.0), 11.0, 600, MUTED, Align::Left);
        if !self.s.phone {
            self.g.text_wrap("Phone transfer is off. Turn it on in Settings.", R::new(pc.x + 14.0, pc.y + 40.0, pc.w - 28.0, 60.0), 12.5, 400, MUTED, Align::Left);
        } else if let Some(err) = self.phone.error.clone() {
            self.g.text_wrap(&format!("Phone transfer {}", err.to_lowercase()), R::new(pc.x + 14.0, pc.y + 40.0, pc.w - 28.0, 80.0), 12.5, 400, MUTED, Align::Left);
        } else if let Some((url, q)) = self.qr.as_ref().map(|(u, q)| (u.clone(), q.clone())) {
            let side = pc.w - 28.0;
            let box_ = R::new(pc.x + 14.0, pc.y + 36.0, side, side);
            self.g.rrect(box_, 12.0, C::rgb(0xffffff));
            let n = q.size();
            let m = (side - 16.0) / n as f32;
            for yy in 0..n { for xx in 0..n { if q.get_module(xx, yy) {
                self.g.rect(R::new(box_.x + 8.0 + xx as f32 * m, box_.y + 8.0 + yy as f32 * m, m + 0.3, m + 0.3), C::rgb(0x111111));
            } } }
            self.g.text_wrap("Scan with your phone's camera. Phone and PC must be on the same Wi-Fi.", R::new(pc.x + 14.0, box_.bottom() + 8.0, pc.w - 28.0, 44.0), 11.5, 400, MUTED, Align::Left);
            self.g.text(&url.replace("http://", ""), R::new(pc.x + 14.0, box_.bottom() + 50.0, pc.w - 28.0, 16.0), 9.5, 400, DIM, Align::Left);
        } else {
            self.g.text("Starting…", R::new(pc.x + 14.0, pc.y + 40.0, pc.w - 28.0, 20.0), 12.5, 400, MUTED, Align::Left);
        }
        let rb = R::new(pc.x + 14.0, pc.bottom() - 46.0, pc.w - 28.0, 32.0);
        self.g.rrect(rb, 10.0, if self.hovered(Act::ShelfReceived) { line() } else { card2() });
        self.g.text("Open received files", rb, 12.5, 500, TEXT, Align::Center);
        self.hit_add(rb, Act::ShelfReceived);
        let _ = ac;
    }
}

/// The part of `r` that is vertically inside `area` (zero height if none).
fn clamp_y(r: R, area: R) -> R {
    let top = r.y.max(area.y);
    let bottom = r.bottom().min(area.bottom());
    R::new(r.x, top, r.w, (bottom - top).max(0.0))
}

impl App {
    // ------------------------------------------------------------ desktop widgets
    fn view_widgets(&mut self, v: R) {
        let ac = C::rgb(self.accent());
        self.g.text("DESKTOP WIDGETS", R::new(v.x, v.y, 300.0, 16.0), 11.0, 600, MUTED, Align::Left);
        self.g.text("Drag a widget on the desktop to move it. Right-click it for more.", R::new(v.x, v.y + 18.0, v.w, 16.0), 12.0, 400, MUTED, Align::Left);
        let colw = (v.w - 16.0) / 2.0;
        for i in 0..crate::widgets::COUNT {
            let on = self.s.widgets_on.get(i).copied().unwrap_or(false);
            let row = R::new(v.x + (i % 2) as f32 * (colw + 16.0), v.y + 46.0 + (i / 2) as f32 * 46.0, colw, 40.0);
            let a = Act::WidgetOn(i);
            self.g.rrect(row, 12.0, if self.hovered(a) { card2() } else { card() });
            let sw = R::new(row.x + 12.0, row.cy() - 10.0, 36.0, 20.0);
            self.g.rrect(sw, 10.0, if on { ac } else { card2() });
            self.g.circle(if on { sw.right() - 10.0 } else { sw.x + 10.0 }, sw.cy(), 7.0, if on { C::rgb(0x111111) } else { MUTED });
            self.g.text(crate::widgets::NAMES[i], R::new(row.x + 60.0, row.y, row.w - 70.0, row.h), 13.0, 500, TEXT, Align::Left);
            self.hit_add(row, a);
        }
        let mut y = v.y + 46.0 + 3.0 * 46.0 + 10.0;
        let chips = |me: &mut App, y: f32, label: &str, opts: &[&str], cur: usize, act: &dyn Fn(usize) -> Act| {
            me.g.text(label, R::new(v.x, y, 80.0, 28.0), 13.0, 400, TEXT, Align::Left);
            for (i, o) in opts.iter().enumerate() {
                let b = R::new(v.x + 80.0 + i as f32 * 88.0, y, 82.0, 28.0);
                let a = act(i);
                me.g.rrect(b, 8.0, if me.hovered(a) { line() } else { card2() });
                if cur == i { me.g.rrect_line(b.inset(1.0), 7.0, ac, 2.0); }
                me.g.text(o, b, 12.0, 600, TEXT, Align::Center);
                me.hit_add(b, a);
            }
        };
        chips(self, y, "Style", &["Card", "Glass", "Minimal"], self.s.widget_style as usize, &|i| Act::WidgetStyle(i as u8));
        y += 36.0;
        chips(self, y, "Size", &["Small", "Medium", "Large"], self.s.widget_size as usize, &|i| Act::WidgetSize(i as u8));
        y += 42.0;
        for (a, label, on) in [(Act::WidgetLock, "Lock positions", self.s.widget_lock), (Act::WidgetSeconds, "Show seconds on the clock", self.s.widget_seconds)] {
            let row = R::new(v.x, y, 300.0, 30.0);
            if self.hovered(a) { self.g.rrect(R::new(row.x - 6.0, row.y, row.w + 12.0, row.h), 8.0, card()); }
            let sw = R::new(row.x, row.cy() - 10.0, 36.0, 20.0);
            self.g.rrect(sw, 10.0, if on { ac } else { card2() });
            self.g.circle(if on { sw.right() - 10.0 } else { sw.x + 10.0 }, sw.cy(), 7.0, if on { C::rgb(0x111111) } else { MUTED });
            self.g.text(label, R::new(row.x + 48.0, row.y, row.w - 48.0, row.h), 13.0, 400, TEXT, Align::Left);
            self.hit_add(row, a);
            y += 34.0;
        }
        let rb = R::new(v.right() - 140.0, y - 34.0 * 2.0 + 2.0, 140.0, 30.0);
        self.g.rrect(rb, 9.0, if self.hovered(Act::WidgetReset) { line() } else { card2() });
        self.g.text("Reset positions", rb, 12.5, 500, TEXT, Align::Center);
        self.hit_add(rb, Act::WidgetReset);
    }
}

impl App {
    // ------------------------------------------------------------ live wallpaper library
    fn view_wallpaper(&mut self, v: R) {
        let ac = C::rgb(self.accent());
        self.g.text("WALLPAPER", R::new(v.x, v.y, 200.0, 16.0), 11.0, 600, MUTED, Align::Left);
        // status
        let status = match (&self.wall, self.s.wall_kind) {
            (Some(w), _) if w.error.is_some() => w.error.clone().unwrap(),
            (Some(w), _) => match self.wall_pause { Some(r) => format!("Live: {} · paused ({})", w.name, r), None => format!("Live: {} · playing", w.name) },
            (None, 3) => "Picture wallpaper set from your library".to_string(),
            _ => "No live wallpaper. Pick one below.".to_string(),
        };
        self.g.text(&status, R::new(v.x, v.y + 18.0, v.w - 250.0, 18.0), 12.0, 400, if self.wall.as_ref().map(|w| w.error.is_some()).unwrap_or(false) { C::rgb(0xff8a80) } else { TEXT }, Align::Left);
        let mut bx = v.right();
        for (label, a, wdt) in [("Stop", Act::WallStop, 56.0), ("Open folder", Act::WallFolder, 92.0), (if self.lib_busy { "Adding…" } else { "Add files…" }, Act::WallAdd, 88.0)] {
            if a == Act::WallStop && self.wall.is_none() && self.s.wall_kind != 3 { continue; }
            bx -= wdt;
            let b = R::new(bx, v.y, wdt, 28.0);
            let main = a == Act::WallAdd;
            self.g.rrect(b, 8.0, if main { ac } else if self.hovered(a) { line() } else { card2() });
            self.g.text(label, b, 12.0, 600, if main { C::rgb(0x111111) } else { TEXT }, Align::Center);
            self.hit_add(b, a);
            bx -= 6.0;
        }
        // the grid: Asmo's own animated wallpapers first, then your library
        let grid = R::new(v.x, v.y + 44.0, v.w, v.h - 44.0 - 78.0);
        self.hit_add(grid, Act::WallList);
        let (tw, th) = (146.0, 108.0);
        let cols = ((grid.w + 10.0) / (tw + 10.0)).floor().max(1.0) as usize;
        let tw = (grid.w - (cols as f32 - 1.0) * 10.0) / cols as f32;
        let n = crate::wallpaper::GENERATED.len() + self.lib.len();
        let rows = (n + cols - 1) / cols;
        self.lib_scroll = self.lib_scroll.clamp(0.0, (rows as f32 * (th + 10.0) - grid.h).max(0.0));
        self.g.clip(grid);
        let lib = self.lib.clone();
        for i in 0..n {
            let t = R::new(grid.x + (i % cols) as f32 * (tw + 10.0), grid.y + (i / cols) as f32 * (th + 10.0) - self.lib_scroll, tw, th);
            if t.bottom() < grid.y || t.y > grid.bottom() { continue; }
            let shot = R::new(t.x, t.y, t.w, th - 26.0);
            let (name, sub, act, current, del) = if i < crate::wallpaper::GENERATED.len() {
                let nm = crate::wallpaper::GENERATED[i];
                self.g.rrect(shot, 10.0, C::rgb(if i == 0 { 0x0b1530 } else { 0x05060a }));
                if i == 0 {
                    for (k, c) in [0x2dd4bf, 0x8b5cf6, 0xff7a59].iter().enumerate() { self.g.circle(shot.x + shot.w * (0.3 + 0.2 * k as f32), shot.cy() + if k == 1 { -8.0 } else { 6.0 }, 26.0, C(*c, 0.35)); }
                } else {
                    for k in 0..14 { let (x, y) = (shot.x + 10.0 + ((k * 37) % 120) as f32 * shot.w / 130.0, shot.y + 8.0 + ((k * 53) % 60) as f32); self.g.circle(x, y, 1.8, C(0xe0f2fe, 0.8)); }
                }
                (nm.to_string(), "Animated · by Asmo".to_string(), Act::WallGen(i), self.s.wall_kind == 2 && self.s.wall_path == nm, None)
            } else {
                let e = &lib[i - crate::wallpaper::GENERATED.len()];
                match self.lib_thumb(&e.path) {
                    Some(b) => self.g.bitmap(&b, shot, 10.0),
                    None => { self.g.rrect(shot, 10.0, card2()); icon(self, if e.video { "music" } else { "wallpaper" }, shot.cx() - 12.0, shot.cy() - 12.0, 24.0, MUTED); }
                }
                let li = i - crate::wallpaper::GENERATED.len();
                let cur = (self.s.wall_kind == 1 || self.s.wall_kind == 3) && self.s.wall_path == e.path;
                (e.name.clone(), format!("{} · {}", if e.video { "Video" } else { "Picture" }, data::fmt_size(e.size)), Act::WallLib(li), cur, Some(Act::WallDel(li)))
            };
            if current { self.g.rrect_line(shot.inset(-1.5), 11.5, ac, 2.5); }
            if self.hovered(act) { self.g.rrect(shot, 10.0, C(0xffffff, 0.08)); }
            self.g.text(&name, R::new(t.x + 2.0, shot.bottom() + 4.0, t.w - 4.0, 14.0), 11.5, 600, TEXT, Align::Left);
            self.g.text(&sub, R::new(t.x + 2.0, shot.bottom() + 18.0, t.w - 4.0, 12.0), 10.0, 400, MUTED, Align::Left);
            self.hit_add(clamp_y(t, grid), act);
            if let Some(d) = del {
                if self.hovered(act) || self.hovered(d) {
                    let x = R::new(shot.right() - 24.0, shot.y + 4.0, 20.0, 20.0);
                    self.g.circle(x.cx(), x.cy(), 10.0, if self.hovered(d) { C::rgb(0xe5484d) } else { C(0x000000, 0.6) });
                    self.g.text("✕", x, 10.0, 600, TEXT, Align::Center);
                    self.hit_add(clamp_y(x, grid), d);
                }
            }
        }
        self.g.unclip();
        if self.lib.is_empty() {
            self.g.text_wrap("Your library is empty. Add files…, drop videos or pictures on this tab, or put them in the folder (Open folder).", R::new(grid.x, grid.y + th + 18.0, grid.w, 40.0), 12.5, 400, MUTED, Align::Left);
        }
        // options
        let oy = v.bottom() - 70.0;
        self.g.text("Fit", R::new(v.x, oy, 40.0, 28.0), 13.0, 400, TEXT, Align::Left);
        for (i, label) in ["Fill", "Fit", "Stretch"].iter().enumerate() {
            let b = R::new(v.x + 36.0 + i as f32 * 74.0, oy, 68.0, 28.0);
            let a = Act::WallFit(i as u8);
            self.g.rrect(b, 8.0, if self.hovered(a) { line() } else { card2() });
            if self.s.wall_fit == i as u8 { self.g.rrect_line(b.inset(1.0), 7.0, ac, 2.0); }
            self.g.text(label, b, 12.0, 600, TEXT, Align::Center);
            self.hit_add(b, a);
        }
        let toggles = [(0u8, "Sound", self.s.wall_sound), (1, "Pause when an app is maximized", self.s.wall_pause_max), (2, "Pause on battery", self.s.wall_pause_battery)];
        let mut tx = v.x;
        for (id, label, on) in toggles {
            let lw = self.g.measure(label, 12.0, 400) + 52.0;
            let row = R::new(tx, oy + 38.0, lw, 28.0);
            let a = Act::WallToggle(id);
            if self.hovered(a) { self.g.rrect(row, 8.0, card()); }
            let sw = R::new(row.x + 4.0, row.cy() - 9.0, 32.0, 18.0);
            self.g.rrect(sw, 9.0, if on { ac } else { card2() });
            self.g.circle(if on { sw.right() - 9.0 } else { sw.x + 9.0 }, sw.cy(), 6.0, if on { C::rgb(0x111111) } else { MUTED });
            self.g.text(label, R::new(row.x + 42.0, row.y, lw - 42.0, row.h), 12.0, 400, TEXT, Align::Left);
            self.hit_add(row, a);
            tx += lw + 8.0;
        }
        self.g.text("Videos use about 50–150 MB while playing.", R::new(v.x + 270.0, oy, v.w - 270.0, 28.0), 11.0, 400, MUTED, Align::Right);
    }
}

impl App {
    // ------------------------------------------------------------ Windows notifications
    fn view_notifs(&mut self, v: R) {
        let ac = C::rgb(self.accent());
        self.g.text("NOTIFICATIONS", R::new(v.x, v.y, 300.0, 16.0), 11.0, 600, MUTED, Align::Left);
        let (access, items) = self.notifs.lock().map(|s| (s.access, s.items.clone())).unwrap_or((crate::notif::Access::Checking, Vec::new()));
        if self.s.notif_on && !items.is_empty() {
            let b = R::new(v.right() - 76.0, v.y - 4.0, 76.0, 26.0);
            self.g.rrect(b, 8.0, if self.hovered(Act::NotifClear) { line() } else { card2() });
            self.g.text("Clear all", b, 12.0, 500, TEXT, Align::Center);
            self.hit_add(b, Act::NotifClear);
        }
        let list = R::new(v.x, v.y + 28.0, v.w, v.h - 28.0 - 44.0);
        let msg_box = |me: &mut App, lines: &[&str], buttons: &[(&str, Act)]| {
            let mut y = list.y + 10.0;
            for l in lines { me.g.text_wrap(l, R::new(list.x, y, list.w, 40.0), 13.0, 400, TEXT, Align::Left); y += 24.0; }
            let mut x = list.x;
            for (label, a) in buttons {
                let w = me.g.measure(label, 12.5, 600) + 28.0;
                let b = R::new(x, y + 8.0, w, 32.0);
                me.g.rrect(b, 9.0, if me.hovered(*a) { ac.a(0.85) } else { ac });
                me.g.text(label, b, 12.5, 600, C::rgb(0x111111), Align::Center);
                me.hit_add(b, *a);
                x += w + 8.0;
            }
        };
        if !self.s.notif_on {
            msg_box(self, &["Notifications in the notch are off."], &[("Turn on", Act::NotifToggle(0))]);
        } else {
            match access {
                crate::notif::Access::Checking => msg_box(self, &["Asking Windows for access to your notifications…"], &[]),
                crate::notif::Access::Denied => msg_box(self, &["Windows hasn't given Asmo access to your notifications.", "Open the settings below and allow notification access, then press Try again."], &[("Open notification settings", Act::NotifPrivacy), ("Try again", Act::NotifRetry)]),
                crate::notif::Access::Unsupported => msg_box(self, &["This version of Windows doesn't let Asmo read notifications.", "Windows 10 (1809 or newer) or Windows 11 is needed."], &[("Try again", Act::NotifRetry)]),
                crate::notif::Access::Allowed if items.is_empty() => msg_box(self, &["No notifications right now. New ones show up here and pop up in the pill."], &[]),
                crate::notif::Access::Allowed => {
                    self.hit_add(list, Act::NotifList);
                    let rh = 60.0;
                    self.notif_scroll = self.notif_scroll.clamp(0.0, (items.len() as f32 * (rh + 6.0) - list.h).max(0.0));
                    let now = crate::media::now_ms();
                    self.g.clip(list);
                    for (i, n) in items.iter().enumerate() {
                        let row = R::new(list.x, list.y + i as f32 * (rh + 6.0) - self.notif_scroll, list.w - 6.0, rh);
                        if row.bottom() < list.y || row.y > list.bottom() { continue; }
                        let a = Act::NotifOpen(n.id);
                        self.g.rrect(row, 12.0, if self.hovered(a) || self.hovered(Act::NotifDel(n.id)) { line() } else { card2() });
                        let ir = R::new(row.x + 12.0, row.y + 14.0, 32.0, 32.0);
                        match self.notif_icon(&n.aumid) { Some(b) => self.g.bitmap(&b, ir, 8.0), None => { self.g.rrect(ir, 8.0, card()); icon(self, "notif", ir.x + 7.0, ir.y + 7.0, 18.0, MUTED); } }
                        let secs = ((now - n.time_ms) / 1000).max(0);
                        let ago = if secs < 60 { "now".to_string() } else if secs < 3600 { format!("{}m", secs / 60) } else if secs < 86400 { format!("{}h", secs / 3600) } else { format!("{}d", secs / 86400) };
                        let tx = ir.right() + 12.0;
                        self.g.text(&n.app, R::new(tx, row.y + 6.0, row.w - 140.0, 16.0), 11.0, 600, MUTED, Align::Left);
                        self.g.text(&ago, R::new(row.right() - 80.0, row.y + 6.0, 40.0, 16.0), 11.0, 400, MUTED, Align::Right);
                        self.g.text(&n.title, R::new(tx, row.y + 22.0, row.right() - tx - 44.0, 18.0), 13.0, 600, TEXT, Align::Left);
                        let body = if self.s.notif_private { "Message hidden".to_string() } else { n.body.clone() };
                        self.g.text(&body, R::new(tx, row.y + 40.0, row.right() - tx - 44.0, 16.0), 12.0, 400, MUTED, Align::Left);
                        self.hit_add(clamp_y(row, list), a);
                        let x = R::new(row.right() - 32.0, row.cy() - 11.0, 22.0, 22.0);
                        if self.hovered(Act::NotifDel(n.id)) { self.g.rrect(x, 6.0, card()); }
                        self.g.text("✕", x, 11.0, 400, MUTED, Align::Center);
                        self.hit_add(clamp_y(x, list), Act::NotifDel(n.id));
                    }
                    self.g.unclip();
                }
            }
        }
        // options
        let oy = v.bottom() - 30.0;
        let mut tx = v.x;
        for (a, label, on) in [(Act::NotifToggle(0), "Show notifications", self.s.notif_on), (Act::NotifToggle(1), "Pop up in the notch", self.s.notif_popup), (Act::NotifToggle(2), "Hide message text", self.s.notif_private)] {
            let lw = self.g.measure(label, 12.0, 400) + 52.0;
            let row = R::new(tx, oy, lw, 28.0);
            if self.hovered(a) { self.g.rrect(row, 8.0, card()); }
            let sw = R::new(row.x + 4.0, row.cy() - 9.0, 32.0, 18.0);
            self.g.rrect(sw, 9.0, if on { ac } else { card2() });
            self.g.circle(if on { sw.right() - 9.0 } else { sw.x + 9.0 }, sw.cy(), 6.0, if on { C::rgb(0x111111) } else { MUTED });
            self.g.text(label, R::new(row.x + 42.0, row.y, lw - 42.0, row.h), 12.0, 400, TEXT, Align::Left);
            self.hit_add(row, a);
            tx += lw + 8.0;
        }
    }
}

fn time_label(h24: bool, h: u32, m: u32) -> String {
    if h24 { format!("{:02}:{:02}", h, m) } else { format!("{}:{:02} {}", if h % 12 == 0 { 12 } else { h % 12 }, m, if h < 12 { "AM" } else { "PM" }) }
}

// ============================================================ little animated bars
fn bars(a: &mut App, x: f32, cy: f32, playing: bool, c: C) {
    let t = a.bars_t + Instant::now().elapsed().as_secs_f32();
    for i in 0..4 {
        let h = if playing { 4.0 + 10.0 * (0.5 + 0.5 * ((t * 6.0) + i as f32 * 1.7).sin()) } else { 4.0 };
        a.g.rrect(R::new(x + i as f32 * 5.0, cy + 7.0 - h, 3.0, h), 1.5, if playing { c } else { c.a(0.5) });
    }
}

// ============================================================ line icons on a 24x24 grid
pub fn icon(a: &mut App, name: &str, x: f32, y: f32, size: f32, c: C) { icon_g(&a.g, name, x, y, size, c) }
pub fn icon_g(g: &crate::gfx::Gfx, name: &str, x: f32, y: f32, size: f32, c: C) {
    let k = size / 24.0;
    let p = |px: f32, py: f32| (x + px * k, y + py * k);
    let w = 1.9 * k.max(0.75);
    match name {
        "home" => { g.poly(&[p(4.0, 11.0), p(12.0, 4.0), p(20.0, 11.0)], c, w); g.poly(&[p(6.0, 10.0), p(6.0, 20.0), p(18.0, 20.0), p(18.0, 10.0)], c, w); }
        "music" => { g.poly(&[p(9.0, 18.0), p(9.0, 6.0), p(20.0, 4.0), p(20.0, 16.0)], c, w); let (cx, cy) = p(6.0, 18.0); g.ring(cx, cy, 3.0 * k, c, w); let (cx, cy) = p(17.0, 16.0); g.ring(cx, cy, 3.0 * k, c, w); }
        "timer" => { let (cx, cy) = p(12.0, 13.0); g.ring(cx, cy, 8.0 * k, c, w); g.poly(&[p(12.0, 9.0), p(12.0, 13.0), p(15.0, 15.0)], c, w); g.poly(&[p(9.0, 2.5), p(15.0, 2.5)], c, w); }
        "sliders" => {
            g.poly(&[p(4.0, 7.0), p(13.0, 7.0)], c, w); g.poly(&[p(19.0, 7.0), p(20.0, 7.0)], c, w);
            g.poly(&[p(4.0, 17.0), p(7.0, 17.0)], c, w); g.poly(&[p(13.0, 17.0), p(20.0, 17.0)], c, w);
            let (cx, cy) = p(16.0, 7.0); g.ring(cx, cy, 2.5 * k, c, w); let (cx, cy) = p(10.0, 17.0); g.ring(cx, cy, 2.5 * k, c, w);
        }
        "gear" => {
            let (cx, cy) = p(12.0, 12.0); g.ring(cx, cy, 3.2 * k, c, w);
            for i in 0..8 { let t = (i as f32 * 45.0f32).to_radians(); g.poly(&[(cx + t.cos() * 6.5 * k, cy + t.sin() * 6.5 * k), (cx + t.cos() * 9.5 * k, cy + t.sin() * 9.5 * k)], c, w); }
        }
        "calendar" => {
            g.rrect_line(crate::gfx::R::new(x + 3.0 * k, y + 5.0 * k, 18.0 * k, 16.0 * k), 3.0 * k, c, w);
            g.poly(&[p(3.0, 10.0), p(21.0, 10.0)], c, w); g.poly(&[p(8.0, 3.0), p(8.0, 7.0)], c, w); g.poly(&[p(16.0, 3.0), p(16.0, 7.0)], c, w);
        }
        "clipboard" => {
            g.rrect_line(crate::gfx::R::new(x + 6.0 * k, y + 4.0 * k, 12.0 * k, 17.0 * k), 2.0 * k, c, w);
            g.poly(&[p(9.0, 4.0), p(9.0, 3.0), p(15.0, 3.0), p(15.0, 4.0)], c, w); g.poly(&[p(9.0, 10.0), p(15.0, 10.0)], c, w); g.poly(&[p(9.0, 14.0), p(15.0, 14.0)], c, w);
        }
        "start" => {
            for (px, py) in [(3.0, 3.0), (13.0, 3.0), (3.0, 13.0)] { g.rrect_line(crate::gfx::R::new(x + px * k, y + py * k, 8.0 * k, 8.0 * k), 2.5 * k, c, w); }
            let (cx, cy) = p(17.0, 17.0); g.ring(cx, cy, 4.0 * k, c, w);
        }
        "bin" | "binfull" => {
            g.poly(&[p(4.0, 7.0), p(20.0, 7.0)], c, w); g.poly(&[p(9.0, 7.0), p(9.0, 4.0), p(15.0, 4.0), p(15.0, 7.0)], c, w);
            g.poly(&[p(6.0, 7.0), p(7.0, 20.0), p(17.0, 20.0), p(18.0, 7.0)], c, w);
            if name == "binfull" { g.fill_poly(&[p(7.6, 11.0), p(16.4, 11.0), p(15.9, 18.5), p(8.1, 18.5)], c.a(0.55)); }
            else { g.poly(&[p(10.0, 11.0), p(10.0, 17.0)], c, w); g.poly(&[p(14.0, 11.0), p(14.0, 17.0)], c, w); }
        }
        "wallpaper" => {
            g.rrect_line(crate::gfx::R::new(x + 3.0 * k, y + 4.0 * k, 18.0 * k, 16.0 * k), 2.5 * k, c, w);
            g.poly(&[p(3.5, 17.0), p(9.0, 11.5), p(13.0, 15.0), p(16.0, 12.5), p(20.5, 17.0)], c, w);
            let (cx, cy) = p(15.5, 8.5); g.circle(cx, cy, 1.6 * k, c);
        }
        "widgets" => {
            g.rrect_line(crate::gfx::R::new(x + 3.0 * k, y + 3.0 * k, 8.0 * k, 10.0 * k), 2.0 * k, c, w);
            g.rrect_line(crate::gfx::R::new(x + 13.0 * k, y + 3.0 * k, 8.0 * k, 6.0 * k), 2.0 * k, c, w);
            g.rrect_line(crate::gfx::R::new(x + 13.0 * k, y + 11.0 * k, 8.0 * k, 10.0 * k), 2.0 * k, c, w);
            g.rrect_line(crate::gfx::R::new(x + 3.0 * k, y + 15.0 * k, 8.0 * k, 6.0 * k), 2.0 * k, c, w);
        }
        "search" => { let (cx, cy) = p(10.5, 10.5); g.ring(cx, cy, 6.5 * k, c, w); g.poly(&[p(15.5, 15.5), p(20.0, 20.0)], c, w); }
        "prev" => { g.poly(&[p(6.0, 5.0), p(6.0, 19.0)], c, w * 1.2); g.fill_poly(&[p(19.0, 5.0), p(8.5, 12.0), p(19.0, 19.0)], c); }
        "next" => { g.poly(&[p(18.0, 5.0), p(18.0, 19.0)], c, w * 1.2); g.fill_poly(&[p(5.0, 5.0), p(15.5, 12.0), p(5.0, 19.0)], c); }
        "play" => g.fill_poly(&[p(7.0, 4.5), p(7.0, 19.5), p(19.5, 12.0)], c),
        "pause" => { g.rrect(crate::gfx::R::new(x + 6.0 * k, y + 5.0 * k, 4.0 * k, 14.0 * k), 1.2 * k, c); g.rrect(crate::gfx::R::new(x + 14.0 * k, y + 5.0 * k, 4.0 * k, 14.0 * k), 1.2 * k, c); }
        "volume" | "mute" => {
            g.fill_poly(&[p(3.0, 9.0), p(7.0, 9.0), p(12.0, 5.0), p(12.0, 19.0), p(7.0, 15.0), p(3.0, 15.0)], c);
            if name == "mute" { g.poly(&[p(16.0, 9.0), p(21.0, 15.0)], c, w); g.poly(&[p(21.0, 9.0), p(16.0, 15.0)], c, w); }
            else { g.poly(&[p(15.5, 9.0), p(16.8, 12.0), p(15.5, 15.0)], c, w); g.poly(&[p(18.5, 6.5), p(20.8, 12.0), p(18.5, 17.5)], c, w); }
        }
        "wifi" => {
            let (cx, cy) = p(12.0, 19.0);
            for (i, r) in [5.0f32, 10.0, 15.0].iter().enumerate() { let _ = i; g.arc(cx, cy, r * k, 315.0, 90.0, c, w); }
            g.circle(cx, cy, 1.4 * k, c);
        }
        "bluetooth" => g.poly(&[p(7.0, 7.0), p(17.0, 16.0), p(12.0, 21.0), p(12.0, 3.0), p(17.0, 8.0), p(7.0, 17.0)], c, w),
        "moon" => { let (cx, cy) = p(12.0, 12.0); g.arc(cx, cy, 8.0 * k, 20.0, 290.0, c, w); g.poly(&[p(14.7, 4.5), p(12.5, 8.5), p(13.5, 13.0), p(19.5, 15.0)], c, w); }
        "sun" => { let (cx, cy) = p(12.0, 12.0); g.ring(cx, cy, 4.0 * k, c, w); for i in 0..8 { let t = (i as f32 * 45.0f32).to_radians(); g.poly(&[(cx + t.cos() * 7.0 * k, cy + t.sin() * 7.0 * k), (cx + t.cos() * 9.5 * k, cy + t.sin() * 9.5 * k)], c, w); } }
        "notif" => { g.poly(&[p(6.0, 16.0), p(6.0, 10.0), p(8.0, 6.0), p(12.0, 4.5), p(16.0, 6.0), p(18.0, 10.0), p(18.0, 16.0), p(20.0, 18.0), p(4.0, 18.0), p(6.0, 16.0)], c, w); g.poly(&[p(10.0, 21.0), p(14.0, 21.0)], c, w); }
        "bell" => { g.poly(&[p(6.0, 16.0), p(6.0, 10.0), p(8.0, 6.0), p(12.0, 4.5), p(16.0, 6.0), p(18.0, 10.0), p(18.0, 16.0), p(20.0, 18.0), p(4.0, 18.0), p(6.0, 16.0)], c, w); g.poly(&[p(10.0, 21.0), p(14.0, 21.0)], c, w); g.poly(&[p(3.0, 3.0), p(21.0, 21.0)], c, w); }
        "screenshot" => {
            for (a1, a2, a3) in [((4.0, 8.0), (4.0, 4.0), (8.0, 4.0)), ((16.0, 4.0), (20.0, 4.0), (20.0, 8.0)), ((20.0, 16.0), (20.0, 20.0), (16.0, 20.0)), ((8.0, 20.0), (4.0, 20.0), (4.0, 16.0))] { g.poly(&[p(a1.0, a1.1), p(a2.0, a2.1), p(a3.0, a3.1)], c, w); }
            let (cx, cy) = p(12.0, 12.0); g.ring(cx, cy, 3.0 * k, c, w);
        }
        "display" => { g.rrect_line(crate::gfx::R::new(x + 3.0 * k, y + 4.0 * k, 18.0 * k, 12.0 * k), 2.0 * k, c, w); g.poly(&[p(8.0, 20.0), p(16.0, 20.0)], c, w); g.poly(&[p(12.0, 16.0), p(12.0, 20.0)], c, w); }
        "activity" => g.poly(&[p(3.0, 12.0), p(7.0, 12.0), p(10.0, 5.0), p(14.0, 19.0), p(17.0, 12.0), p(21.0, 12.0)], c, w),
        "calc" => { g.rrect_line(crate::gfx::R::new(x + 5.0 * k, y + 3.0 * k, 14.0 * k, 18.0 * k), 2.0 * k, c, w); g.poly(&[p(8.5, 7.0), p(15.5, 7.0)], c, w); for (px, py) in [(9.0, 12.0), (15.0, 12.0), (9.0, 16.5), (15.0, 16.5)] { let (cx, cy) = p(px, py); g.circle(cx, cy, 1.2 * k, c); } }
        "folder" => g.poly(&[p(3.0, 7.0), p(3.0, 18.0), p(21.0, 18.0), p(21.0, 9.0), p(11.5, 9.0), p(9.5, 6.0), p(3.0, 6.0), p(3.0, 7.0)], c, w),
        "lock" => { g.rrect_line(crate::gfx::R::new(x + 5.0 * k, y + 11.0 * k, 14.0 * k, 10.0 * k), 2.0 * k, c, w); g.poly(&[p(8.0, 11.0), p(8.0, 8.0), p(9.5, 5.0), p(12.0, 4.0), p(14.5, 5.0), p(16.0, 8.0), p(16.0, 11.0)], c, w); }
        _ => {}
    }
}

// ============================================================ weather drawings (Asmo's own, not emoji)
fn weather_icon(a: &mut App, code: i32, x: f32, y: f32, size: f32) { weather_icon_g(&a.g, code, x, y, size) }
pub fn weather_icon_g(g: &crate::gfx::Gfx, code: i32, x: f32, y: f32, size: f32) {
    let k = size / 24.0;
    let p = |px: f32, py: f32| (x + px * k, y + py * k);
    let sun = C::rgb(0xffc44d);
    let cloud = C::rgb(0xd9dbe3);
    let rain = C::rgb(0x5aa9ff);
    let draw_cloud = |g: &crate::gfx::Gfx, dx: f32, dy: f32, col: C| {
        let (cx, cy) = p(9.0 + dx, 14.0 + dy); g.circle(cx, cy, 4.5 * k, col);
        let (cx, cy) = p(14.0 + dx, 11.5 + dy); g.circle(cx, cy, 5.5 * k, col);
        let (cx, cy) = p(18.0 + dx, 15.0 + dy); g.circle(cx, cy, 3.8 * k, col);
        g.rrect(crate::gfx::R::new(x + (8.0 + dx) * k, y + (13.0 + dy) * k, 11.0 * k, 5.8 * k), 2.5 * k, col);
    };
    let draw_sun = |g: &crate::gfx::Gfx, cx: f32, cy: f32, r: f32| {
        let (cx, cy) = p(cx, cy);
        g.circle(cx, cy, r * k, sun);
        for i in 0..8 { let t = (i as f32 * 45.0f32).to_radians(); g.line(cx + t.cos() * (r + 2.0) * k, cy + t.sin() * (r + 2.0) * k, cx + t.cos() * (r + 4.0) * k, cy + t.sin() * (r + 4.0) * k, sun, 1.6 * k); }
    };
    match code {
        0 => draw_sun(g, 12.0, 12.0, 5.0),
        1 | 2 => { draw_sun(g, 9.0, 9.0, 3.8); draw_cloud(g, 0.5, 1.5, cloud); }
        3 => { draw_cloud(g, -1.5, -1.0, C::rgb(0x9a9ca6)); draw_cloud(g, 0.5, 1.0, cloud); }
        45 | 48 => { for (i, yy) in [8.0f32, 12.0, 16.0].iter().enumerate() { let (x0, y0) = p(4.0 + i as f32 * 1.5, *yy); let (x1, _) = p(20.0 - i as f32 * 1.5, *yy); g.line(x0, y0, x1, y0, cloud, 1.8 * k); } }
        51..=67 | 80..=82 => { draw_cloud(g, 0.0, -2.0, cloud); for i in 0..3 { let (x0, y0) = p(9.0 + i as f32 * 3.5, 19.0); g.line(x0, y0, x0 - 1.2 * k, y0 + 3.0 * k, rain, 1.6 * k); } }
        71..=77 | 85 | 86 => { draw_cloud(g, 0.0, -2.0, cloud); for i in 0..3 { let (cx, cy) = p(9.0 + i as f32 * 3.5, 20.5); g.circle(cx, cy, 1.1 * k, C::rgb(0xffffff)); } }
        95..=99 => { draw_cloud(g, 0.0, -2.0, C::rgb(0x9a9ca6)); g.fill_poly(&[p(13.0, 16.0), p(10.0, 21.0), p(12.5, 21.0), p(11.0, 24.0), p(15.5, 18.5), p(13.0, 18.5), p(14.5, 16.0)], sun); }
        _ => draw_cloud(g, 0.0, 0.0, cloud),
    }
}
