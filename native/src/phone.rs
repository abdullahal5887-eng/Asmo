//! Phone transfer over Wi-Fi: a tiny web server. The phone opens a page (from the QR code) to send files
//! and text to the PC and to download files from the shelf. A random token in the link keeps others out.
use std::collections::hash_map::RandomState;
use std::hash::{BuildHasher, Hasher};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream, UdpSocket};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use windows::Win32::Foundation::*;
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

pub const PORT: u16 = 47821;

pub enum PhoneEvent { Text(String), Files(Vec<String>) }

/// What the phone page shows; the window keeps it up to date.
#[derive(Default, Clone)]
pub struct View {
    pub shelf: Vec<(u64, String, String, Option<u64>)>,
    pub clip: String,
    /// what's playing on the PC, for the remote
    pub media: crate::media::Media,
}

pub struct Phone {
    pub token: String,
    pub view: Arc<Mutex<View>>,
    pub events: Arc<Mutex<Vec<PhoneEvent>>>,
    pub running: bool,
    pub error: Option<String>,
}

pub fn random_hex() -> String {
    let a = RandomState::new().build_hasher().finish();
    let mut h = RandomState::new().build_hasher();
    h.write_u64(a);
    format!("{:016x}", h.finish() ^ a.rotate_left(17))
}

pub fn lan_ip() -> String {
    // asks the OS which local address it would use; no packet is sent
    UdpSocket::bind("0.0.0.0:0").and_then(|s| { s.connect("8.8.8.8:80")?; s.local_addr() }).map(|a| a.ip().to_string()).unwrap_or_else(|_| "127.0.0.1".into())
}

pub fn received_dir() -> std::path::PathBuf {
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{FOLDERID_Downloads, SHGetKnownFolderPath, KF_FLAG_DEFAULT};
    let base = unsafe {
        match SHGetKnownFolderPath(&FOLDERID_Downloads, KF_FLAG_DEFAULT, None) {
            Ok(p) => { let s = p.to_string().unwrap_or_default(); CoTaskMemFree(Some(p.0 as _)); s }
            Err(_) => format!("{}\\Downloads", std::env::var("USERPROFILE").unwrap_or_default()),
        }
    };
    std::path::Path::new(&base).join("Asmo")
}

impl Phone {
    /// The token is kept between runs, so a phone that saved the page (Add to Home Screen) keeps working.
    pub fn new(token: String) -> Phone {
        Phone { token, view: Arc::new(Mutex::new(View::default())), events: Arc::new(Mutex::new(Vec::new())), running: false, error: None }
    }
    pub fn url(&self) -> String { format!("http://{}:{}/?t={}", lan_ip(), PORT, self.token) }

    pub fn start(&mut self, hwnd: HWND, msg: u32, media_tx: std::sync::mpsc::Sender<crate::media::Cmd>) {
        if self.running { return; }
        let listener = match TcpListener::bind(("0.0.0.0", PORT)) {
            Ok(l) => l,
            Err(e) => { self.error = Some(format!("Couldn't start ({})", e)); return; }
        };
        self.running = true; self.error = None;
        let (token, view, events, h) = (self.token.clone(), self.view.clone(), self.events.clone(), hwnd.0 as isize);
        let tx = Arc::new(Mutex::new(media_tx));
        std::thread::spawn(move || {
            for conn in listener.incoming().flatten() {
                let (token, view, events, tx) = (token.clone(), view.clone(), events.clone(), tx.clone());
                std::thread::spawn(move || {
                    let _ = conn.set_read_timeout(Some(Duration::from_secs(60)));
                    if let Some(ev) = handle(conn, &token, &view, &tx) {
                        if let Ok(mut q) = events.lock() { q.push(ev); }
                        unsafe { let _ = PostMessageW(HWND(h as _), msg, WPARAM(0), LPARAM(0)); }
                    }
                });
            }
        });
    }
}

// ------------------------------------------------------------ HTTP
struct Conn { s: TcpStream, buf: Vec<u8>, left: usize }
impl Conn {
    /// read more of the body into buf; false when there is no more
    fn fill(&mut self) -> bool {
        if self.left == 0 { return false; }
        let mut tmp = vec![0u8; (64 * 1024).min(self.left.max(1))];
        match self.s.read(&mut tmp) {
            Ok(0) | Err(_) => { self.left = 0; false }
            Ok(n) => { let n = n.min(self.left); self.buf.extend_from_slice(&tmp[..n]); self.left -= n; true }
        }
    }
}
fn find(h: &[u8], n: &[u8]) -> Option<usize> { if n.is_empty() || h.len() < n.len() { return None; } h.windows(n.len()).position(|w| w == n) }

fn respond(s: &mut TcpStream, status: &str, ctype: &str, body: &[u8], extra: &str) {
    let head = format!("HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\n{}\r\n", status, ctype, body.len(), extra);
    let _ = s.write_all(head.as_bytes());
    let _ = s.write_all(body);
}

fn handle(mut s: TcpStream, token: &str, view: &Arc<Mutex<View>>, tx: &Arc<Mutex<std::sync::mpsc::Sender<crate::media::Cmd>>>) -> Option<PhoneEvent> {
    // request line + headers
    let mut buf = Vec::new();
    let mut tmp = [0u8; 8192];
    let head_end = loop {
        let n = s.read(&mut tmp).ok()?;
        if n == 0 { return None; }
        buf.extend_from_slice(&tmp[..n]);
        if let Some(i) = find(&buf, b"\r\n\r\n") { break i; }
        if buf.len() > 32 * 1024 { return None; }
    };
    let head = String::from_utf8_lossy(&buf[..head_end]).to_string();
    let body_start = buf[head_end + 4..].to_vec();
    let mut lines = head.split("\r\n");
    let mut first = lines.next()?.split(' ');
    let method = first.next()?.to_string();
    let target = first.next()?.to_string();
    let mut clen = 0usize;
    let mut ctype = String::new();
    for l in lines {
        if let Some((k, v)) = l.split_once(':') {
            match k.trim().to_ascii_lowercase().as_str() { "content-length" => clen = v.trim().parse().unwrap_or(0), "content-type" => ctype = v.trim().to_string(), _ => {} }
        }
    }
    let (path, query) = target.split_once('?').unwrap_or((target.as_str(), ""));
    if method == "GET" && (path == "/icon.png" || path == "/apple-touch-icon.png") {
        let head = format!("HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\nCache-Control: max-age=86400\r\nConnection: close\r\n\r\n", ICON.len());
        let _ = s.write_all(head.as_bytes());
        let _ = s.write_all(ICON);
        return None;
    }
    let ok = query.split('&').any(|kv| kv == format!("t={}", token));
    if !ok { respond(&mut s, "403 Forbidden", "text/plain; charset=utf-8", "Scan the QR code in Asmo to connect.".as_bytes(), ""); return None; }

    if method == "GET" && path == "/manifest.webmanifest" {
        let m = format!(r##"{{"name":"Asmo Remote","short_name":"Asmo","start_url":"/?t={t}","scope":"/","display":"standalone","background_color":"#0c0c0e","theme_color":"#0c0c0e","icons":[{{"src":"/icon.png","sizes":"512x512","type":"image/png","purpose":"any"}}]}}"##, t = token);
        respond(&mut s, "200 OK", "application/manifest+json", m.as_bytes(), "");
        return None;
    }
    if method == "GET" && path == "/api/state" {
        let v = view.lock().map(|g| g.media.clone()).unwrap_or_default();
        unsafe { let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED); }
        let (vol, muted) = crate::sys::volume().unwrap_or((0.0, false));
        let j = serde_json::json!({ "title": v.title, "artist": v.artist, "album": v.album, "playing": v.playing, "pos": v.pos_now(), "dur": v.duration, "art": v.art_gen, "hasArt": v.art.is_some(), "volume": vol, "muted": muted });
        respond(&mut s, "200 OK", "application/json", j.to_string().as_bytes(), "");
        return None;
    }
    if method == "GET" && path == "/api/art" {
        let art = view.lock().ok().and_then(|g| g.media.art.clone());
        match art {
            Some(a) => { let ct = if a.starts_with(&[0x89, b'P']) { "image/png" } else { "image/jpeg" }; respond(&mut s, "200 OK", ct, &a, "") }
            None => respond(&mut s, "404 Not Found", "text/plain", b"", ""),
        }
        return None;
    }
    if method == "POST" && path == "/api/cmd" {
        let raw = query.split('&').find_map(|kv| kv.strip_prefix("c=")).unwrap_or("");
        let c = pct_decode(raw);
        remote_cmd(&c, tx);
        respond(&mut s, "204 No Content", "text/plain", b"", "");
        return None;
    }
    if method == "GET" && path == "/" {
        let v = view.lock().map(|g| g.clone()).unwrap_or_default();
        respond(&mut s, "200 OK", "text/html; charset=utf-8", page(token, &v).as_bytes(), "");
        return None;
    }
    if method == "GET" && path.starts_with("/dl/") {
        let id: u64 = path[4..].parse().unwrap_or(0);
        let item = view.lock().ok().and_then(|g| g.shelf.iter().find(|f| f.0 == id).cloned());
        if let Some((_, p, name, _)) = item {
            if let Ok(mut f) = std::fs::File::open(&p) {
                let len = f.metadata().map(|m| m.len()).unwrap_or(0);
                let head = format!("HTTP/1.1 200 OK\r\nContent-Type: application/octet-stream\r\nContent-Length: {}\r\nContent-Disposition: attachment; filename*=UTF-8''{}\r\nConnection: close\r\n\r\n", len, crate::net::enc(&name));
                let _ = s.write_all(head.as_bytes());
                let _ = std::io::copy(&mut f, &mut s);
                return None;
            }
        }
        respond(&mut s, "404 Not Found", "text/plain", b"Not found", "");
        return None;
    }
    if method == "POST" && (path == "/up" || path == "/text") {
        let boundary = ctype.split(';').find_map(|p| p.trim().strip_prefix("boundary=")).map(|b| b.trim_matches('"').to_string());
        let mut c = Conn { s: s.try_clone().ok()?, buf: body_start, left: clen.saturating_sub(0) };
        c.left = clen.saturating_sub(c.buf.len());
        let ev = match boundary { Some(b) => multipart(&mut c, &b), None => None };
        let loc = format!("Location: /?t={}\r\n", token);
        respond(&mut s, "303 See Other", "text/plain", b"", &loc);
        return ev;
    }
    respond(&mut s, "404 Not Found", "text/plain", b"Not found", "");
    None
}

/// Stream a multipart/form-data body: files go straight to disk, the "text" field is collected.
fn multipart(c: &mut Conn, boundary: &str) -> Option<PhoneEvent> {
    let delim = format!("\r\n--{}", boundary).into_bytes();
    // the body starts with "--boundary" (no leading CRLF): pretend it had one
    let mut data = b"\r\n".to_vec();
    data.extend_from_slice(&c.buf);
    c.buf = data;
    let dir = received_dir();
    let mut saved = Vec::new();
    let mut text = String::new();
    loop {
        // find the next delimiter
        let i = loop { if let Some(i) = find(&c.buf, &delim) { break i; } if !c.fill() { return finish(saved, text); } };
        c.buf.drain(..i + delim.len());
        while c.buf.len() < 2 { if !c.fill() { return finish(saved, text); } }
        if &c.buf[..2] == b"--" { break; }
        // part headers
        let he = loop { if let Some(i) = find(&c.buf, b"\r\n\r\n") { break i; } if !c.fill() || c.buf.len() > 16384 { return finish(saved, text); } };
        let headers = String::from_utf8_lossy(&c.buf[..he]).to_string();
        c.buf.drain(..he + 4);
        let disp = headers.lines().find(|l| l.to_ascii_lowercase().starts_with("content-disposition")).unwrap_or("").to_string();
        let field = |key: &str| disp.split(';').find_map(|p| p.trim().strip_prefix(&format!("{}=", key)).map(|v| v.trim_matches('"').to_string()));
        let name = field("name").unwrap_or_default();
        let filename = field("filename").filter(|f| !f.is_empty());
        // part body, up to the next delimiter (put back for the loop above)
        let mut file = filename.as_ref().and_then(|f| {
            let _ = std::fs::create_dir_all(&dir);
            let p = unique(&dir, &safe_name(f));
            std::fs::File::create(&p).ok().map(|h| (h, p))
        });
        let mut field_val: Vec<u8> = Vec::new();
        loop {
            if let Some(i) = find(&c.buf, &delim) {
                let chunk: Vec<u8> = c.buf.drain(..i).collect();
                if let Some((h, _)) = file.as_mut() { let _ = h.write_all(&chunk); } else if field_val.len() < 1 << 20 { field_val.extend_from_slice(&chunk); }
                break;
            }
            let keep = delim.len();
            if c.buf.len() > keep {
                let n = c.buf.len() - keep;
                let chunk: Vec<u8> = c.buf.drain(..n).collect();
                if let Some((h, _)) = file.as_mut() { let _ = h.write_all(&chunk); } else if field_val.len() < 1 << 20 { field_val.extend_from_slice(&chunk); }
            }
            if !c.fill() { break; }
        }
        if let Some((_, p)) = file { saved.push(p.display().to_string()); }
        else if name == "text" { text = String::from_utf8_lossy(&field_val).trim().to_string(); }
    }
    finish(saved, text)
}
fn finish(saved: Vec<String>, text: String) -> Option<PhoneEvent> {
    if !saved.is_empty() { Some(PhoneEvent::Files(saved)) } else if !text.is_empty() { Some(PhoneEvent::Text(text)) } else { None }
}
fn safe_name(n: &str) -> String {
    let base = n.rsplit(['/', '\\']).next().unwrap_or("file");
    let s: String = base.chars().map(|c| if "<>:\"/\\|?*".contains(c) || (c as u32) < 32 { '_' } else { c }).take(180).collect();
    if s.trim().is_empty() { "file".into() } else { s }
}
fn unique(dir: &std::path::Path, name: &str) -> std::path::PathBuf {
    let p = dir.join(name);
    if !p.exists() { return p; }
    let (stem, ext) = match name.rfind('.') { Some(i) if i > 0 => (&name[..i], &name[i..]), _ => (name, "") };
    for i in 1.. { let q = dir.join(format!("{} ({}){}", stem, i, ext)); if !q.exists() { return q; } }
    p
}

/// The app's icon for the phone's Home Screen.
const ICON: &[u8] = include_bytes!("../res/icon512.png");

/// A remote control command from the phone. Only this short list is accepted.
fn remote_cmd(c: &str, tx: &Arc<Mutex<std::sync::mpsc::Sender<crate::media::Cmd>>>) {
    use crate::media::Cmd;
    use windows::Win32::UI::Input::KeyboardAndMouse::*;
    let media = |m: Cmd| { if let Ok(t) = tx.lock() { let _ = t.send(m); } };
    let key = |vk: VIRTUAL_KEY| unsafe { keybd_event(vk.0 as u8, 0, KEYBD_EVENT_FLAGS(0), 0); keybd_event(vk.0 as u8, 0, KEYEVENTF_KEYUP, 0); };
    unsafe { let _ = windows::Win32::System::Com::CoInitializeEx(None, windows::Win32::System::Com::COINIT_MULTITHREADED); }
    match c {
        "toggle" => media(Cmd::Toggle),
        "next" => media(Cmd::Next),
        "prev" => media(Cmd::Prev),
        "mute" => crate::sys::toggle_mute(),
        "volup" => { let v = crate::sys::volume().map(|v| v.0).unwrap_or(0.5); crate::sys::set_volume(v + 0.05); }
        "voldown" => { let v = crate::sys::volume().map(|v| v.0).unwrap_or(0.5); crate::sys::set_volume(v - 0.05); }
        // slides: PowerPoint, Google Slides, PDF viewers and most others use these keys
        "slide-next" => key(VK_RIGHT),
        "slide-prev" => key(VK_LEFT),
        "slide-start" => key(VK_F5),
        "slide-end" => key(VK_ESCAPE),
        "slide-black" => key(VK_B),
        "slide-first" => key(VK_HOME),
        "slide-last" => key(VK_END),
        other => {
            if let Some(v) = other.strip_prefix("vol=").and_then(|v| v.parse::<f32>().ok()) { crate::sys::set_volume(v); }
            else if let Some(p) = other.strip_prefix("seek=").and_then(|v| v.parse::<f64>().ok()) { media(Cmd::Seek(p)); }
        }
    }
}

/// Undo the phone's URL encoding ("vol%3D0.7" -> "vol=0.7").
fn pct_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'%' && i + 2 < b.len() + 0 && i + 2 <= b.len() - 1 {
            if let Ok(v) = u8::from_str_radix(&s[i + 1..i + 3], 16) { out.push(v); i += 3; continue; }
        }
        out.push(if b[i] == b'+' { b' ' } else { b[i] });
        i += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

fn esc(s: &str) -> String { s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;") }

fn page(token: &str, v: &View) -> String {
    let files: String = v.shelf.iter().filter(|f| f.3.is_some()).map(|(id, _, name, size)| format!("<a class=\"f\" href=\"/dl/{}?t={}\">{}<span>{}</span></a>", id, token, esc(name), size.map(crate::data::fmt_size).unwrap_or_default())).collect();
    let files = if files.is_empty() { "<p class=\"m\">Drop files on Asmo's Shelf on your PC and they appear here.</p>".to_string() } else { files };
    let clip = if v.clip.is_empty() { "<p class=\"m\">Empty.</p>".to_string() } else { format!("<pre>{}</pre>", esc(&v.clip.chars().take(2000).collect::<String>())) };
    PAGE.replace("{T}", token).replace("{FILES}", &files).replace("{CLIP}", &clip)
}

const PAGE: &str = r##"<!doctype html><html><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1,viewport-fit=cover,user-scalable=no">
<meta name="apple-mobile-web-app-capable" content="yes"><meta name="mobile-web-app-capable" content="yes">
<meta name="apple-mobile-web-app-status-bar-style" content="black-translucent"><meta name="apple-mobile-web-app-title" content="Asmo">
<meta name="theme-color" content="#0c0c0e"><link rel="apple-touch-icon" href="/apple-touch-icon.png"><link rel="manifest" href="/manifest.webmanifest?t={T}">
<title>Asmo Remote</title>
<style>
:root{--a:#ff7a59;--bg:#0c0c0e;--c:#17171b;--c2:#212127;--t:#f2f2f4;--m:#8b8b95}
*{box-sizing:border-box;-webkit-tap-highlight-color:transparent}
body{margin:0;background:var(--bg);color:var(--t);font:15px/1.4 -apple-system,system-ui,"Segoe UI",sans-serif;padding:calc(env(safe-area-inset-top) + 14px) 18px calc(env(safe-area-inset-bottom) + 86px);max-width:560px;margin:auto;user-select:none;-webkit-user-select:none}
h1{font-size:22px;margin:4px 0 2px}.m{color:var(--m);font-size:14px}.err{color:#ff8a80}
.view{display:none}.view.on{display:block}
.card{background:var(--c);border-radius:22px;padding:18px;margin-top:14px}
.art{width:100%;aspect-ratio:1;border-radius:18px;background:var(--c2) center/cover;display:grid;place-items:center;color:var(--m);font-size:40px}
.tt{font-size:19px;font-weight:700;margin-top:14px;white-space:nowrap;overflow:hidden;text-overflow:ellipsis}.ar{color:var(--m);white-space:nowrap;overflow:hidden;text-overflow:ellipsis}
.bar{height:6px;background:var(--c2);border-radius:3px;margin:14px 0 4px;overflow:hidden}.bar i{display:block;height:100%;background:var(--a);width:0}
.times{display:flex;justify-content:space-between;color:var(--m);font-size:12px}
.ctl{display:flex;justify-content:center;align-items:center;gap:22px;margin-top:10px}
button{font:inherit;color:inherit;border:0;background:var(--c2);border-radius:50%;width:58px;height:58px;display:grid;place-items:center;cursor:pointer}
button:active{transform:scale(.93);opacity:.85}button.big{width:76px;height:76px;background:var(--t);color:#111}
svg{width:26px;height:26px;fill:currentColor}
.vol{display:flex;align-items:center;gap:12px;margin-top:6px}.vol input{flex:1;accent-color:var(--a);height:30px}.vol button{width:44px;height:44px}
.slides{display:grid;grid-template-columns:1fr 1fr;gap:12px;margin-top:14px}
.slides button{border-radius:22px;width:auto;height:auto;padding:16px 10px;font-weight:600;font-size:14px;display:flex;flex-direction:column;gap:6px}
.slides .huge{grid-column:span 1;height:190px;font-size:17px;background:var(--a);color:#111}
.f{display:flex;justify-content:space-between;gap:10px;padding:14px;background:var(--c);border-radius:14px;margin-bottom:8px;color:var(--t);text-decoration:none;word-break:break-all}
.f span{color:var(--m);white-space:nowrap}
h2{font-size:12px;color:var(--a);text-transform:uppercase;letter-spacing:.08em;margin:24px 0 10px}
input[type=file]{width:100%;padding:16px;border:2px dashed #3a3a42;border-radius:14px;color:#ccc}
textarea{width:100%;min-height:80px;background:#111;color:var(--t);border:1px solid #2a2a30;border-radius:14px;padding:10px;font:inherit}
.wide{border-radius:14px;width:100%;height:auto;padding:13px;background:var(--a);color:#111;font-weight:700;margin-top:10px}
pre{white-space:pre-wrap;word-break:break-word;background:#111;border-radius:14px;padding:10px;font:13px ui-monospace,monospace;color:#ccc;max-height:180px;overflow:auto;user-select:text;-webkit-user-select:text}
nav{position:fixed;left:0;right:0;bottom:0;display:flex;justify-content:space-around;background:rgba(18,18,22,.92);backdrop-filter:blur(18px);-webkit-backdrop-filter:blur(18px);padding:8px 0 calc(env(safe-area-inset-bottom) + 8px);border-top:1px solid #222}
nav a{color:var(--m);text-decoration:none;font-size:11px;display:flex;flex-direction:column;align-items:center;gap:2px;width:90px}
nav a.on{color:var(--a)}nav svg{width:24px;height:24px}
.hint{font-size:12.5px;color:var(--m);margin-top:12px}
</style></head><body>
<h1>Asmo</h1><div class="m" id="st">Connecting to your PC…</div>

<section class="view on" id="v-remote">
 <div class="card">
  <div class="art" id="art">♪</div>
  <div class="tt" id="tt">Nothing playing</div><div class="ar" id="ar">Play music on your PC</div>
  <div class="bar" id="bar"><i id="fill"></i></div><div class="times"><span id="pos">0:00</span><span id="dur">0:00</span></div>
  <div class="ctl">
   <button onclick="cmd('prev')" aria-label="Previous"><svg viewBox="0 0 24 24"><path d="M6 5h2v14H6zM20 5v14L9.5 12z"/></svg></button>
   <button class="big" onclick="cmd('toggle');flip()" aria-label="Play or pause" id="pp"><svg viewBox="0 0 24 24" id="ppi"><path d="M7 4.5v15l12.5-7.5z"/></svg></button>
   <button onclick="cmd('next')" aria-label="Next"><svg viewBox="0 0 24 24"><path d="M16 5h2v14h-2zM4 5v14l10.5-7z"/></svg></button>
  </div>
 </div>
 <div class="card">
  <div class="m">PC volume</div>
  <div class="vol">
   <button onclick="cmd('mute')" aria-label="Mute" id="mb"><svg viewBox="0 0 24 24"><path d="M3 9h4l5-4v14l-5-4H3z"/></svg></button>
   <input type="range" min="0" max="100" id="vol" oninput="volSet(this.value)">
   <span id="vv" class="m" style="width:44px;text-align:right">--</span>
  </div>
 </div>
</section>

<section class="view" id="v-slides">
 <div class="slides">
  <button class="huge" onclick="cmd('slide-prev')"><svg viewBox="0 0 24 24"><path d="M15.5 4 7.5 12l8 8 1.5-1.5L10.5 12 17 5.5z"/></svg>Previous</button>
  <button class="huge" onclick="cmd('slide-next')"><svg viewBox="0 0 24 24"><path d="M8.5 4 7 5.5 13.5 12 7 18.5 8.5 20l8-8z"/></svg>Next</button>
  <button onclick="cmd('slide-start')">▶<span>Start slideshow</span></button>
  <button onclick="cmd('slide-end')">■<span>End slideshow</span></button>
  <button onclick="cmd('slide-first')">⇤<span>First slide</span></button>
  <button onclick="cmd('slide-last')">⇥<span>Last slide</span></button>
  <button onclick="cmd('slide-black')" style="grid-column:span 2">◼<span>Blank the screen (press again to show)</span></button>
 </div>
 <p class="hint">Works with PowerPoint, Google Slides, PDF viewers and most presentation apps. Click the presentation on your PC once first, so it receives the keys.</p>
</section>

<section class="view" id="v-files">
 <h2>Send to PC</h2><form class="card" method="post" action="/up?t={T}" enctype="multipart/form-data"><input type="file" name="f" multiple><button class="wide">Send files</button></form>
 <form class="card" method="post" action="/text?t={T}" enctype="multipart/form-data"><textarea name="text" placeholder="Text or a link to put on the PC clipboard"></textarea><button class="wide">Send text</button></form>
 <h2>Get from PC</h2>{FILES}
 <h2>PC clipboard</h2>{CLIP}
</section>

<nav>
 <a href="#remote" class="on" data-v="remote"><svg viewBox="0 0 24 24"><path d="M9 18V6l11-2v12" fill="none" stroke="currentColor" stroke-width="2"/><circle cx="6" cy="18" r="3"/><circle cx="17" cy="16" r="3"/></svg>Remote</a>
 <a href="#slides" data-v="slides"><svg viewBox="0 0 24 24"><rect x="3" y="4" width="18" height="12" rx="2" fill="none" stroke="currentColor" stroke-width="2"/><path d="M8 20h8M12 16v4" stroke="currentColor" stroke-width="2"/></svg>Slides</a>
 <a href="#files" data-v="files"><svg viewBox="0 0 24 24"><path d="M3 7a2 2 0 0 1 2-2h4l2 2h8a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2z" fill="none" stroke="currentColor" stroke-width="2"/></svg>Files</a>
</nav>
<script>
const T="{T}";
const q=s=>document.querySelector(s);
function show(v){document.querySelectorAll('.view').forEach(e=>e.classList.toggle('on',e.id==='v-'+v));document.querySelectorAll('nav a').forEach(a=>a.classList.toggle('on',a.dataset.v===v));}
document.querySelectorAll('nav a').forEach(a=>a.onclick=e=>{e.preventDefault();show(a.dataset.v);history.replaceState(null,'','#'+a.dataset.v)});
if(location.hash) show(location.hash.slice(1));
function cmd(c){fetch('/api/cmd?t='+T+'&c='+encodeURIComponent(c),{method:'POST'}).then(()=>setTimeout(poll,250)).catch(()=>{});if(navigator.vibrate)navigator.vibrate(10);}
let vt=null;function volSet(v){q('#vv').textContent=v+'%';clearTimeout(vt);vt=setTimeout(()=>cmd('vol='+(v/100)),60);dragging=Date.now();}
let dragging=0,state=null,artGen=-1;
const fmt=s=>{s=Math.max(0,Math.floor(s||0));return Math.floor(s/60)+':'+String(s%60).padStart(2,'0')};
function flip(){if(state){state.playing=!state.playing;render();}}
function render(){
 const s=state;if(!s)return;
 const has=s.title||s.artist;
 q('#tt').textContent=has?s.title:'Nothing playing';q('#ar').textContent=has?[s.artist,s.album].filter(Boolean).join(' · '):'Play music on your PC';
 q('#ppi').innerHTML=s.playing?'<path d="M6.5 4.5h4v15h-4zM13.5 4.5h4v15h-4z"/>':'<path d="M7 4.5v15l12.5-7.5z"/>';
 q('#pos').textContent=fmt(s.pos);q('#dur').textContent=fmt(s.dur);q('#fill').style.width=s.dur?(Math.min(1,s.pos/s.dur)*100)+'%':'0';
 if(s.art!==artGen){artGen=s.art;const a=q('#art');if(s.hasArt){a.style.backgroundImage='url(/api/art?t='+T+'&g='+s.art+')';a.textContent='';}else{a.style.backgroundImage='';a.textContent='♪';}}
 if(Date.now()-dragging>1500){q('#vol').value=Math.round(s.volume*100);q('#vv').textContent=s.muted?'Muted':Math.round(s.volume*100)+'%';}
 q('#mb').style.background=s.muted?'var(--a)':'';q('#mb').style.color=s.muted?'#111':'';
}
q('#bar').onclick=e=>{if(!state||!state.dur)return;const r=e.currentTarget.getBoundingClientRect();cmd('seek='+(((e.clientX-r.left)/r.width)*state.dur).toFixed(1));};
async function poll(){
 if(document.hidden)return;
 try{const r=await fetch('/api/state?t='+T,{cache:'no-store'});if(!r.ok)throw 0;state=await r.json();q('#st').textContent='Connected to your PC';q('#st').className='m';render();}
 catch(e){q('#st').textContent="Can't reach your PC. Is Asmo running, and are you on the same Wi-Fi?";q('#st').className='m err';}
}
setInterval(()=>{if(state&&state.playing){state.pos+=1;render();}},1000);
setInterval(poll,2000);poll();
document.addEventListener('visibilitychange',poll);
</script></body></html>"##;
