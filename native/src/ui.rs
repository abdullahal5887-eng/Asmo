//! Everything Asmo draws: the closed pill and the open panel's tabs.
use crate::gfx::{Align, C, R};
use crate::net::{weather_label, Lyrics};
use crate::{clock_text, fmt_dur, Act, App, Tab, ACCENTS, PANEL_H, PANEL_W, WIN_W};
use std::time::Instant;

const BG: C = C::rgb(0x050506);
const CARD: C = C::rgb(0x141417);
const CARD2: C = C::rgb(0x1c1c21);
const LINE: C = C::rgb(0x26262c);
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
        self.g.island(island, rad, BG);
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
            self.g.circle(r.x + 20.0, r.cy(), 4.0, ac);
            self.g.text(&text, R::new(mid.x + 16.0, r.y, mid.w - 24.0, r.h), 13.0, 600, TEXT, Align::Center);
        } else if self.timer.running {
            icon(self, "timer", r.x + 12.0, r.cy() - 9.0, 18.0, ac);
            let t = format!("{} · {}", self.timer.mode, fmt_dur(self.timer.left as f64));
            self.g.text(&t, R::new(mid.x + 20.0, r.y, mid.w - 40.0, r.h), 13.0, 600, TEXT, Align::Center);
        } else if self.m.has() {
            let art = R::new(r.x + 10.0, r.cy() - 11.0, 22.0, 22.0);
            match self.art.clone() { Some(b) => self.g.bitmap(&b, art, 6.0), None => { self.g.rrect(art, 6.0, CARD2); icon(self, "music", art.x + 4.0, art.y + 4.0, 14.0, MUTED); } }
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
        self.g.rect(R::new(p.x + 58.0, p.y + 14.0, 1.0, p.h - 28.0), LINE);
        let tabs = [(Tab::Home, "home"), (Tab::Music, "music"), (Tab::Timer, "timer"), (Tab::Controls, "sliders")];
        for (i, (t, ic)) in tabs.iter().enumerate() {
            let b = R::new(p.x + 9.0, p.y + 16.0 + i as f32 * 44.0, 40.0, 40.0);
            self.rail_button(b, *t, ic, ac);
        }
        let b = R::new(p.x + 9.0, p.bottom() - 54.0, 40.0, 40.0);
        self.rail_button(b, Tab::Settings, "gear", ac);
        let v = R::new(p.x + 78.0, p.y + 18.0, p.w - 98.0, p.h - 38.0);
        match self.tab {
            Tab::Home => self.view_home(v),
            Tab::Music => self.view_music(v),
            Tab::Timer => self.view_timer(v),
            Tab::Controls => self.view_controls(v),
            Tab::Settings => self.view_settings(v),
        }
    }
    fn rail_button(&mut self, b: R, t: Tab, ic: &str, ac: C) {
        let on = self.tab == t;
        if on { self.g.rrect(b, 12.0, ac); } else if self.hovered(Act::Tab(t)) { self.g.rrect(b, 12.0, CARD2); }
        icon(self, ic, b.x + 11.0, b.y + 11.0, 18.0, if on { C::rgb(0x111111) } else if self.hovered(Act::Tab(t)) { TEXT } else { MUTED });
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
        self.g.rrect(clock, 18.0, CARD);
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
        let sb = R::new(clock.x + 16.0, clock.bottom() - 50.0, clock.w - 32.0, 34.0);
        self.g.rrect(sb, 10.0, if self.hovered(Act::Search) { LINE } else { CARD2 });
        icon(self, "search", sb.x + 10.0, sb.y + 9.0, 16.0, MUTED);
        self.g.text("Search the web…", R::new(sb.x + 34.0, sb.y, sb.w - 40.0, sb.h), 13.0, 400, MUTED, Align::Left);
        self.hit_add(sb, Act::Search);

        // weather
        self.g.rrect(wthr, 18.0, CARD);
        let w = self.weather.lock().ok().and_then(|g| g.clone());
        if self.s.lat.is_none() {
            self.g.text("Weather", R::new(wthr.x + 16.0, wthr.y + 14.0, 200.0, 20.0), 13.0, 400, MUTED, Align::Left);
            let b = R::new(wthr.x + 16.0, wthr.y + 50.0, 150.0, 32.0);
            self.g.rrect(b, 10.0, if self.hovered(Act::City) { LINE } else { CARD2 });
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
        self.g.rrect(now, 18.0, CARD);
        let art = R::new(now.x + 16.0, now.cy() - 32.0, 64.0, 64.0);
        match self.art.clone() { Some(b) if self.m.has() => self.g.bitmap(&b, art, 14.0), _ => { self.g.rrect(art, 14.0, CARD2); icon(self, "music", art.x + 21.0, art.y + 21.0, 22.0, MUTED); } }
        let tx = art.right() + 12.0;
        let tw = now.right() - tx - 14.0;
        if self.m.has() {
            self.g.text(&self.m.title.clone(), R::new(tx, art.y - 2.0, tw, 20.0), 14.0, 600, TEXT, Align::Left);
            self.g.text(&self.m.artist.clone(), R::new(tx, art.y + 18.0, tw, 18.0), 13.0, 400, MUTED, Align::Left);
            for (i, name) in ["prev", if self.m.playing { "pause" } else { "play" }, "next"].iter().enumerate() {
                let b = R::new(tx + i as f32 * 36.0, art.y + 40.0, 30.0, 30.0);
                let a = Act::Media(i as u8);
                self.g.circle(b.cx(), b.cy(), 15.0, if self.hovered(a) { LINE } else { CARD2 });
                icon(self, name, b.x + 8.0, b.y + 8.0, 14.0, TEXT);
                self.hit_add(b, a);
            }
        } else {
            self.g.text("Nothing playing", R::new(tx, art.y + 10.0, tw, 20.0), 14.0, 600, TEXT, Align::Left);
            self.g.text("Music from any app shows here", R::new(tx, art.y + 32.0, tw, 18.0), 13.0, 400, MUTED, Align::Left);
        }

        // focus
        self.g.rrect(focus, 18.0, CARD);
        self.g.text("FOCUS", R::new(focus.x + 16.0, focus.y + 12.0, 120.0, 16.0), 11.0, 600, MUTED, Align::Left);
        let ac = C::rgb(self.accent());
        let cx = focus.x + 60.0; let cy = focus.cy() + 10.0;
        self.g.ring(cx, cy, 34.0, CARD2, 6.0);
        let frac = if self.timer.total > 0 { self.timer.left as f32 / self.timer.total as f32 } else { 0.0 };
        self.g.arc(cx, cy, 34.0, 0.0, 360.0 * frac, ac, 6.0);
        self.g.text(&fmt_dur(self.timer.left as f64), R::new(cx - 34.0, cy - 12.0, 68.0, 24.0), 15.0, 600, TEXT, Align::Center);
        let b = R::new(focus.x + 112.0, cy - 17.0, focus.w - 128.0, 34.0);
        self.g.rrect(b, 10.0, if self.timer.running { CARD2 } else { ac });
        self.g.text(if self.timer.running { "Pause" } else if self.timer.left < self.timer.total { "Resume" } else { "Start" }, b, 13.0, 600, if self.timer.running { TEXT } else { C::rgb(0x111111) }, Align::Center);
        self.hit_add(b, Act::TimerStart);
    }

    // ------------------------------------------------------------ music
    fn view_music(&mut self, v: R) {
        let ac = C::rgb(self.accent());
        let lw = 250.0;
        let art = R::new(v.x + (lw - 150.0) / 2.0, v.y, 150.0, 150.0);
        match self.art.clone() { Some(b) if self.m.has() => self.g.bitmap(&b, art, 20.0), _ => { self.g.rrect(art, 20.0, CARD2); icon(self, "music", art.x + 55.0, art.y + 55.0, 40.0, MUTED); } }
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
        self.g.rrect(bar, 2.5, CARD2);
        if dur > 0.0 { self.g.rrect(R::new(bar.x, bar.y, bar.w * (pos / dur).min(1.0) as f32, bar.h), 2.5, ac); }
        self.hit_add(R::new(bar.x, bar.y - 8.0, bar.w, bar.h + 16.0), Act::Seek);
        // controls
        let cy = py + 46.0;
        let cx = v.x + lw / 2.0;
        for (i, (dx, rr, name)) in [(-56.0, 20.0, "prev"), (0.0, 26.0, if self.m.playing { "pause" } else { "play" }), (56.0, 20.0, "next")].iter().enumerate() {
            let a = Act::Media(i as u8);
            let main = i == 1;
            self.g.circle(cx + dx, cy, *rr, if main { TEXT } else if self.hovered(a) { LINE } else { CARD2 });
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
        self.g.ring(cx, cy, 100.0, CARD2, 7.0);
        let frac = if self.timer.total > 0 { self.timer.left as f32 / self.timer.total as f32 } else { 0.0 };
        self.g.arc(cx, cy, 100.0, 0.0, 360.0 * frac, ac, 7.0);
        self.g.text(&fmt_dur(self.timer.left as f64), R::new(cx - 90.0, cy - 34.0, 180.0, 52.0), 44.0, 300, TEXT, Align::Center);
        let sub = format!("{}{}", self.timer.mode, if self.timer.running { "" } else { " · paused" });
        self.g.text(&sub, R::new(cx - 90.0, cy + 18.0, 180.0, 20.0), 13.0, 400, MUTED, Align::Center);

        let sx = v.x + 270.0;
        let names = ["Focus 25", "Focus 50", "Break 5", "Break 15"];
        for (i, n) in names.iter().enumerate() {
            let b = R::new(sx + (i % 2) as f32 * 116.0, v.y + 70.0 + (i / 2) as f32 * 42.0, 110.0, 36.0);
            self.g.rrect(b, 10.0, if self.hovered(Act::Preset(i)) { LINE } else { CARD2 });
            if self.timer.preset == i { self.g.rrect_line(b.inset(1.0), 9.0, ac, 2.0); }
            self.g.text(n, b, 13.0, 500, TEXT, Align::Center);
            self.hit_add(b, Act::Preset(i));
        }
        // custom length
        let y = v.y + 166.0;
        let minus = R::new(sx, y, 36.0, 36.0);
        let plus = R::new(sx + 112.0, y, 36.0, 36.0);
        for (b, a, t) in [(minus, Act::TimerMinus, "−"), (plus, Act::TimerPlus, "+")] {
            self.g.rrect(b, 10.0, if self.hovered(a) { LINE } else { CARD2 });
            self.g.text(t, b, 18.0, 500, TEXT, Align::Center);
            self.hit_add(b, a);
        }
        self.g.text(&format!("{} min", self.timer.custom), R::new(sx + 36.0, y, 76.0, 36.0), 14.0, 600, TEXT, Align::Center);
        let set = R::new(sx + 156.0, y, 70.0, 36.0);
        self.g.rrect(set, 10.0, if self.hovered(Act::TimerSet) { LINE } else { CARD2 });
        if self.timer.preset == 99 { self.g.rrect_line(set.inset(1.0), 9.0, ac, 2.0); }
        self.g.text("Set", set, 13.0, 500, TEXT, Align::Center);
        self.hit_add(set, Act::TimerSet);
        // start / reset
        let st = R::new(sx, y + 52.0, 110.0, 40.0);
        let rs = R::new(sx + 116.0, y + 52.0, 110.0, 40.0);
        self.g.rrect(st, 10.0, ac);
        self.g.text(if self.timer.running { "Pause" } else if self.timer.left < self.timer.total { "Resume" } else { "Start" }, st, 14.0, 600, C::rgb(0x111111), Align::Center);
        self.hit_add(st, Act::TimerStart);
        self.g.rrect(rs, 10.0, if self.hovered(Act::TimerReset) { LINE } else { CARD2 });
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
        let card = R::new(v.x, v.y, v.w, 64.0);
        self.g.rrect(card, 18.0, CARD);
        let mb = R::new(card.x + 14.0, card.y + 12.0, 40.0, 40.0);
        self.g.rrect(mb, 12.0, if self.hovered(Act::Mute) { LINE } else { CARD2 });
        let (vol, muted) = self.vol.unwrap_or((0.0, false));
        icon(self, if muted { "mute" } else { "volume" }, mb.x + 10.0, mb.y + 10.0, 20.0, TEXT);
        self.hit_add(mb, Act::Mute);
        let sl = R::new(mb.right() + 18.0, card.cy() - 3.0, card.w - 150.0, 6.0);
        self.g.rrect(sl, 3.0, CARD2);
        self.g.rrect(R::new(sl.x, sl.y, sl.w * vol, sl.h), 3.0, ac);
        self.g.circle(sl.x + sl.w * vol, sl.cy(), 8.0, ac);
        self.hit_add(R::new(sl.x - 8.0, sl.y - 14.0, sl.w + 16.0, sl.h + 28.0), Act::Volume);
        let label = if self.vol.is_none() { "--".to_string() } else if muted { "Muted".into() } else { format!("{}%", (vol * 100.0).round()) };
        self.g.text(&label, R::new(card.right() - 66.0, card.y, 52.0, card.h), 13.0, 400, MUTED, Align::Right);

        let tw = (v.w - 24.0) / 4.0;
        let icons = ["wifi", "bluetooth", "moon", "sun", "bell", "screenshot", "display", "volume", "activity", "calc", "folder", "lock"];
        for (i, (name, _)) in TILES.iter().enumerate() {
            let b = R::new(v.x + (i % 4) as f32 * (tw + 8.0), card.bottom() + 10.0 + (i / 4) as f32 * 90.0, tw, 82.0);
            let a = Act::Tile(i);
            self.g.rrect(b, 16.0, if self.hovered(a) { CARD2 } else { CARD });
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
        self.g.text("Weather city", R::new(v.x, y, 200.0, 20.0), 13.0, 400, TEXT, Align::Left);
        let city = if self.s.city.is_empty() { "Not set".to_string() } else { self.s.city.clone() };
        self.g.text(&city, R::new(v.x + 110.0, y, 260.0, 20.0), 13.0, 400, MUTED, Align::Left);
        let b = R::new(v.x + 380.0, y - 6.0, 90.0, 30.0);
        self.g.rrect(b, 9.0, if self.hovered(Act::City) { LINE } else { CARD2 });
        self.g.text("Change…", b, 12.5, 500, TEXT, Align::Center);
        self.hit_add(b, Act::City);
        y += 40.0;
        let toggles = [(0u8, "24-hour clock", self.s.use24h), (1, "Show lyrics (from lrclib.net)", self.s.lyrics), (2, "Hide while a full-screen app or game is open", self.s.hide_fullscreen), (3, "Start with Windows", self.autostart)];
        for (id, label, on) in toggles {
            let row = R::new(v.x, y, 470.0, 30.0);
            let a = Act::Toggle(id);
            if self.hovered(a) { self.g.rrect(R::new(row.x - 6.0, row.y, row.w + 12.0, row.h), 8.0, CARD); }
            let sw = R::new(row.x, row.cy() - 10.0, 36.0, 20.0);
            self.g.rrect(sw, 10.0, if on { ac } else { CARD2 });
            self.g.circle(if on { sw.right() - 10.0 } else { sw.x + 10.0 }, sw.cy(), 7.0, if on { C::rgb(0x111111) } else { MUTED });
            self.g.text(label, R::new(row.x + 48.0, row.y, row.w - 48.0, row.h), 13.0, 400, TEXT, Align::Left);
            self.hit_add(row, a);
            y += 36.0;
        }
        y += 6.0;
        self.g.text("Accent colour", R::new(v.x, y, 200.0, 20.0), 13.0, 400, TEXT, Align::Left);
        y += 28.0;
        for (i, c) in ACCENTS.iter().enumerate() {
            let x = v.x + 13.0 + i as f32 * 36.0;
            if i == self.s.accent { self.g.ring(x, y + 13.0, 16.0, TEXT, 2.0); }
            self.g.circle(x, y + 13.0, 13.0, C::rgb(*c));
            self.hit_add(R::new(x - 14.0, y - 1.0, 28.0, 28.0), Act::Accent(i));
        }
        let about = format!("Asmo 2.0 (native) · using {:.1} MB of memory · right-click the tray icon to quit", self.mem_mb);
        self.g.text(&about, R::new(v.x, v.bottom() - 20.0, v.w, 18.0), 12.0, 400, MUTED, Align::Left);
    }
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
pub fn icon(a: &mut App, name: &str, x: f32, y: f32, size: f32, c: C) {
    let k = size / 24.0;
    let p = |px: f32, py: f32| (x + px * k, y + py * k);
    let w = 1.9 * k.max(0.75);
    let g = &a.g;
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
fn weather_icon(a: &mut App, code: i32, x: f32, y: f32, size: f32) {
    let k = size / 24.0;
    let p = |px: f32, py: f32| (x + px * k, y + py * k);
    let sun = C::rgb(0xffc44d);
    let cloud = C::rgb(0xd9dbe3);
    let rain = C::rgb(0x5aa9ff);
    let g = &a.g;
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
