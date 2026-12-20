//! HTTPS GET through WinHTTP (built into Windows: no TLS library in the exe), plus weather and lyrics lookups.
use std::ffi::c_void;
use windows::core::*;
use windows::Win32::Networking::WinHttp::*;

fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() }

/// GET an https:// URL and return the body as text (None on any failure or non-200 status).
pub fn get(url: &str) -> Option<String> {
    let rest = url.strip_prefix("https://")?;
    let (host, path) = match rest.find('/') { Some(i) => (&rest[..i], &rest[i..]), None => (rest, "/") };
    unsafe {
        let session = WinHttpOpen(w!("Asmo/2.0 (Windows notch app)"), WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, PCWSTR::null(), PCWSTR::null(), 0);
        if session.is_null() { return None; }
        let _ = WinHttpSetTimeouts(session, 5000, 5000, 8000, 8000);
        let h = wide(host);
        let conn = WinHttpConnect(session, PCWSTR(h.as_ptr()), INTERNET_DEFAULT_HTTPS_PORT, 0);
        let mut out = None;
        if !conn.is_null() {
            let p = wide(path);
            let req = WinHttpOpenRequest(conn, w!("GET"), PCWSTR(p.as_ptr()), PCWSTR::null(), PCWSTR::null(), std::ptr::null(), WINHTTP_FLAG_SECURE);
            if !req.is_null() {
                if WinHttpSendRequest(req, None, None, 0, 0, 0).is_ok() && WinHttpReceiveResponse(req, std::ptr::null_mut()).is_ok() {
                    let mut status: u32 = 0;
                    let mut len = std::mem::size_of::<u32>() as u32;
                    let _ = WinHttpQueryHeaders(req, WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER, PCWSTR::null(), Some(&mut status as *mut u32 as *mut c_void), &mut len, std::ptr::null_mut());
                    if status == 200 {
                        let mut body: Vec<u8> = Vec::new();
                        loop {
                            let mut avail: u32 = 0;
                            if WinHttpQueryDataAvailable(req, &mut avail).is_err() || avail == 0 { break; }
                            let start = body.len();
                            body.resize(start + avail as usize, 0);
                            let mut read: u32 = 0;
                            if WinHttpReadData(req, body[start..].as_mut_ptr() as *mut c_void, avail, &mut read).is_err() { break; }
                            body.truncate(start + read as usize);
                            if read == 0 || body.len() > 4 * 1024 * 1024 { break; }
                        }
                        out = String::from_utf8(body).ok();
                    }
                }
                let _ = WinHttpCloseHandle(req);
            }
            let _ = WinHttpCloseHandle(conn);
        }
        let _ = WinHttpCloseHandle(session);
        out
    }
}

pub fn enc(s: &str) -> String {
    let mut o = String::new();
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => o.push(b as char),
            _ => o.push_str(&format!("%{:02X}", b)),
        }
    }
    o
}

// ------------------------------------------------------------ weather (Open-Meteo, no key)
#[derive(Clone, Default)]
pub struct Weather { pub temp: f32, pub code: i32, pub hi: f32, pub lo: f32, pub hours: Vec<(u32, i32, f32)> }

pub fn geocode(name: &str) -> Option<(String, f64, f64)> {
    let body = get(&format!("https://geocoding-api.open-meteo.com/v1/search?count=1&name={}", enc(name)))?;
    let v: serde_json::Value = serde_json::from_str(&body).ok()?;
    let r = v.get("results")?.get(0)?;
    let city = r.get("name")?.as_str()?.to_string();
    let country = r.get("country").and_then(|c| c.as_str()).unwrap_or("");
    let label = if country.is_empty() { city } else { format!("{}, {}", city, country) };
    Some((label, r.get("latitude")?.as_f64()?, r.get("longitude")?.as_f64()?))
}

pub fn weather(lat: f64, lon: f64) -> Option<Weather> {
    let url = format!("https://api.open-meteo.com/v1/forecast?latitude={:.4}&longitude={:.4}&current=temperature_2m,weather_code&hourly=temperature_2m,weather_code&daily=temperature_2m_max,temperature_2m_min&forecast_days=2&timezone=auto", lat, lon);
    let v: serde_json::Value = serde_json::from_str(&get(&url)?).ok()?;
    let cur = v.get("current")?;
    let now = cur.get("time")?.as_str()?.to_string();
    let times = v.get("hourly")?.get("time")?.as_array()?;
    let temps = v.get("hourly")?.get("temperature_2m")?.as_array()?;
    let codes = v.get("hourly")?.get("weather_code")?.as_array()?;
    let start = times.iter().position(|t| t.as_str().map(|s| s > now.as_str()).unwrap_or(false)).unwrap_or(0);
    let mut hours = Vec::new();
    let mut i = start;
    while i < times.len() && hours.len() < 5 {
        let hour = times[i].as_str().and_then(|s| s.get(11..13)).and_then(|h| h.parse().ok()).unwrap_or(0);
        hours.push((hour, codes[i].as_i64().unwrap_or(0) as i32, temps[i].as_f64().unwrap_or(0.0) as f32));
        i += 3;
    }
    let daily = v.get("daily")?;
    Some(Weather {
        temp: cur.get("temperature_2m")?.as_f64()? as f32,
        code: cur.get("weather_code")?.as_i64()? as i32,
        hi: daily.get("temperature_2m_max")?.get(0)?.as_f64()? as f32,
        lo: daily.get("temperature_2m_min")?.get(0)?.as_f64()? as f32,
        hours,
    })
}

pub fn weather_label(code: i32) -> &'static str {
    match code {
        0 => "Clear", 1 => "Mostly clear", 2 => "Partly cloudy", 3 => "Cloudy", 45 | 48 => "Fog",
        51..=57 => "Drizzle", 61..=67 => "Rain", 71..=77 => "Snow", 80..=82 => "Showers", 85 | 86 => "Snow showers",
        95..=99 => "Thunderstorm", _ => "",
    }
}

// ------------------------------------------------------------ lyrics (fetched at run time from lrclib.net)
#[derive(Clone)]
pub enum Lyrics { None, Plain(Vec<String>), Synced(Vec<(f64, String)>) }

fn clean_title(t: &str) -> String {
    let mut s = t.to_string();
    for open in ['(', '['] {
        if let Some(i) = s.find(open) {
            let low = s[i..].to_lowercase();
            if ["official", "lyric", "audio", "video", "hd", "4k", "remaster"].iter().any(|w| low.contains(w)) { s.truncate(i); }
        }
    }
    s.trim().to_string()
}

pub fn lyrics(title: &str, artist: &str, duration: f64) -> Lyrics {
    let artist = artist.split([',', '&']).next().unwrap_or("").split(" feat").next().unwrap_or("").trim().to_string();
    let title = clean_title(title);
    let mut url = format!("https://lrclib.net/api/get?track_name={}&artist_name={}", enc(&title), enc(&artist));
    if duration > 0.0 { url.push_str(&format!("&duration={}", duration.round() as i64)); }
    let mut v: Option<serde_json::Value> = get(&url).and_then(|b| serde_json::from_str(&b).ok());
    let has = |v: &serde_json::Value| v.get("syncedLyrics").and_then(|s| s.as_str()).is_some() || v.get("plainLyrics").and_then(|s| s.as_str()).is_some();
    if !v.as_ref().map(has).unwrap_or(false) {
        let q = format!("https://lrclib.net/api/search?q={}", enc(&format!("{} {}", title, artist).trim().to_string()));
        if let Some(arr) = get(&q).and_then(|b| serde_json::from_str::<serde_json::Value>(&b).ok()).and_then(|a| a.as_array().cloned()) {
            v = arr.iter().find(|x| x.get("syncedLyrics").and_then(|s| s.as_str()).is_some()).cloned().or_else(|| arr.first().cloned());
        }
    }
    let v = match v { Some(v) => v, None => return Lyrics::None };
    if let Some(s) = v.get("syncedLyrics").and_then(|s| s.as_str()) {
        let mut lines = Vec::new();
        for l in s.lines() {
            let l = l.trim();
            if !l.starts_with('[') { continue; }
            if let Some(end) = l.find(']') {
                let ts = &l[1..end];
                let mut it = ts.split(':');
                if let (Some(m), Some(sec)) = (it.next(), it.next()) {
                    if let (Ok(m), Ok(sec)) = (m.parse::<f64>(), sec.parse::<f64>()) {
                        let text = l[end + 1..].trim();
                        lines.push((m * 60.0 + sec, if text.is_empty() { "♪".to_string() } else { text.to_string() }));
                    }
                }
            }
        }
        if !lines.is_empty() { return Lyrics::Synced(lines); }
    }
    if let Some(s) = v.get("plainLyrics").and_then(|s| s.as_str()) {
        return Lyrics::Plain(s.lines().map(|l| l.to_string()).collect());
    }
    Lyrics::None
}
