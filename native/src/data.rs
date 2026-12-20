//! Saved data (reminders, clipboard history, shelf) and small date helpers (no date library needed).
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone)]
pub struct Reminder { pub id: u64, pub text: String, pub when: u64, pub done: bool, pub notified: bool }

#[derive(Serialize, Deserialize, Clone)]
pub struct Clip { pub id: u64, pub text: String, pub time: i64 }

#[derive(Serialize, Deserialize, Clone)]
pub struct ShelfItem { pub id: u64, pub path: String, pub name: String, pub size: Option<u64>, pub dir: bool }

/// A dock pin. kind: 0 = app or file, 1 = folder (opens as a stack), 2 = a settings link (ms-settings:)
#[derive(Serialize, Deserialize, Clone)]
pub struct Pin { pub id: u64, pub kind: u8, pub path: String, pub name: String }

#[derive(Serialize, Deserialize, Clone, Default)]
#[serde(default)]
pub struct Data {
    pub pins: Vec<Pin>,
    pub pins_ready: bool,
    pub reminders: Vec<Reminder>,
    pub clipboard: Vec<Clip>,
    pub shelf: Vec<ShelfItem>,
    pub next_id: u64,
}

impl Data {
    fn path() -> std::path::PathBuf {
        let base = std::env::var("APPDATA").unwrap_or_else(|_| ".".into());
        std::path::Path::new(&base).join("Asmo").join("native-data.json")
    }
    pub fn load() -> Data {
        let mut d: Data = std::fs::read_to_string(Self::path()).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default();
        d.shelf.retain(|f| std::path::Path::new(&f.path).exists());
        d
    }
    pub fn save(&self) {
        let p = Self::path();
        if let Some(dir) = p.parent() { let _ = std::fs::create_dir_all(dir); }
        if let Ok(j) = serde_json::to_string(self) { let _ = std::fs::write(p, j); }
    }
    pub fn id(&mut self) -> u64 { self.next_id += 1; self.next_id }

    pub fn add_clip(&mut self, text: String) -> bool {
        if text.trim().is_empty() || text.len() > 20_000 { return false; }
        if self.clipboard.first().map(|c| c.text == text).unwrap_or(false) { return false; }
        self.clipboard.retain(|c| c.text != text);
        let id = self.id();
        self.clipboard.insert(0, Clip { id, text, time: crate::media::now_ms() });
        self.clipboard.truncate(40);
        true
    }
    pub fn add_shelf(&mut self, path: &str) -> bool {
        if self.shelf.iter().any(|f| f.path.eq_ignore_ascii_case(path)) { return false; }
        let meta = match std::fs::metadata(path) { Ok(m) => m, Err(_) => return false };
        let name = std::path::Path::new(path).file_name().map(|n| n.to_string_lossy().to_string()).unwrap_or_else(|| path.to_string());
        let id = self.id();
        self.shelf.insert(0, ShelfItem { id, path: path.to_string(), name, size: if meta.is_dir() { None } else { Some(meta.len()) }, dir: meta.is_dir() });
        self.shelf.truncate(60);
        true
    }
}

// ------------------------------------------------------------ dates
/// Local date-time packed as YYYYMMDDHHMM so it sorts and compares as a number.
pub fn key(y: u32, m: u32, d: u32, h: u32, min: u32) -> u64 { y as u64 * 100_000_000 + m as u64 * 1_000_000 + d as u64 * 10_000 + h as u64 * 100 + min as u64 }
pub fn unkey(k: u64) -> (u32, u32, u32, u32, u32) {
    ((k / 100_000_000) as u32, (k / 1_000_000 % 100) as u32, (k / 10_000 % 100) as u32, (k / 100 % 100) as u32, (k % 100) as u32)
}
pub fn day_of(k: u64) -> u64 { k / 10_000 }
pub fn now() -> (u32, u32, u32, u32, u32) {
    let t = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    (t.wYear as u32, t.wMonth as u32, t.wDay as u32, t.wHour as u32, t.wMinute as u32)
}
pub fn now_key() -> u64 { let (y, m, d, h, mi) = now(); key(y, m, d, h, mi) }
pub fn days_in_month(y: u32, m: u32) -> u32 {
    match m { 1 | 3 | 5 | 7 | 8 | 10 | 12 => 31, 4 | 6 | 9 | 11 => 30, _ => if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 { 29 } else { 28 } }
}
/// 0 = Sunday … 6 = Saturday
pub fn weekday(y: u32, m: u32, d: u32) -> u32 {
    let t = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let y = if m < 3 { y - 1 } else { y };
    (y + y / 4 - y / 100 + y / 400 + t[(m - 1) as usize] + d) % 7
}
/// Day of the year, 1-based.
pub fn ordinal(y: u32, m: u32, d: u32) -> u32 { (1..m).map(|mm| days_in_month(y, mm)).sum::<u32>() + d }
pub fn days_in_year(y: u32) -> u32 { if days_in_month(y, 2) == 29 { 366 } else { 365 } }
fn iso_weeks_in_year(y: u32) -> u32 {
    let p = |y: u32| (y + y / 4 - y / 100 + y / 400) % 7;
    if p(y) == 4 || p(y - 1) == 3 { 53 } else { 52 }
}
/// ISO 8601 week number (weeks start on Monday; week 1 holds the first Thursday).
pub fn iso_week(y: u32, m: u32, d: u32) -> u32 {
    let wd = match weekday(y, m, d) { 0 => 7, n => n };
    let w = (ordinal(y, m, d) as i32 - wd as i32 + 10) / 7;
    if w < 1 { iso_weeks_in_year(y - 1) } else if w as u32 > iso_weeks_in_year(y) { 1 } else { w as u32 }
}
pub fn add_days(y: u32, m: u32, d: u32, n: i32) -> (u32, u32, u32) {
    let (mut y, mut m, mut d) = (y as i32, m as i32, d as i32 + n);
    loop {
        if d < 1 { m -= 1; if m < 1 { m = 12; y -= 1; } d += days_in_month(y as u32, m as u32) as i32; }
        else if d > days_in_month(y as u32, m as u32) as i32 { d -= days_in_month(y as u32, m as u32) as i32; m += 1; if m > 12 { m = 1; y += 1; } }
        else { break; }
    }
    (y as u32, m as u32, d as u32)
}

/// Read a reminder typed as one line: "14:30 Call Rahim", "3pm Dentist", "9:15am Bus", or just "Call Rahim".
/// Returns (hour, minute, text); hour is None when no time was given.
pub fn parse_reminder(s: &str) -> (Option<(u32, u32)>, String) {
    let s = s.trim();
    let mut parts = s.splitn(2, char::is_whitespace);
    let first = parts.next().unwrap_or("").to_lowercase();
    let rest = parts.next().unwrap_or("").trim().to_string();
    let (num, pm, am) = if let Some(n) = first.strip_suffix("pm") { (n, true, false) } else if let Some(n) = first.strip_suffix("am") { (n, false, true) } else { (first.as_str(), false, false) };
    let (hs, ms) = match num.split_once([':', '.']) { Some((a, b)) => (a, b), None => (num, "0") };
    if let (Ok(mut h), Ok(mi)) = (hs.parse::<u32>(), ms.parse::<u32>()) {
        let looks_like_time = num.contains(':') || num.contains('.') || pm || am;
        if looks_like_time && h <= 23 && mi <= 59 && !rest.is_empty() {
            if pm && h < 12 { h += 12; }
            if am && h == 12 { h = 0; }
            return (Some((h, mi)), rest);
        }
    }
    (None, s.to_string())
}

pub fn fmt_size(n: u64) -> String {
    let u = ["B", "KB", "MB", "GB"];
    let mut v = n as f64;
    let mut i = 0;
    while v >= 1024.0 && i < 3 { v /= 1024.0; i += 1; }
    if i == 0 { format!("{} B", n) } else { format!("{:.1} {}", v, u[i]) }
}
