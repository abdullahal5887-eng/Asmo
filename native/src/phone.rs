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
pub struct View { pub shelf: Vec<(u64, String, String, Option<u64>)>, pub clip: String }

pub struct Phone {
    pub token: String,
    pub view: Arc<Mutex<View>>,
    pub events: Arc<Mutex<Vec<PhoneEvent>>>,
    pub running: bool,
    pub error: Option<String>,
}

fn random_hex() -> String {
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
    pub fn new() -> Phone {
        Phone { token: random_hex(), view: Arc::new(Mutex::new(View::default())), events: Arc::new(Mutex::new(Vec::new())), running: false, error: None }
    }
    pub fn url(&self) -> String { format!("http://{}:{}/?t={}", lan_ip(), PORT, self.token) }

    pub fn start(&mut self, hwnd: HWND, msg: u32) {
        if self.running { return; }
        let listener = match TcpListener::bind(("0.0.0.0", PORT)) {
            Ok(l) => l,
            Err(e) => { self.error = Some(format!("Couldn't start ({})", e)); return; }
        };
        self.running = true; self.error = None;
        let (token, view, events, h) = (self.token.clone(), self.view.clone(), self.events.clone(), hwnd.0 as isize);
        std::thread::spawn(move || {
            for conn in listener.incoming().flatten() {
                let (token, view, events) = (token.clone(), view.clone(), events.clone());
                std::thread::spawn(move || {
                    let _ = conn.set_read_timeout(Some(Duration::from_secs(60)));
                    if let Some(ev) = handle(conn, &token, &view) {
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

fn handle(mut s: TcpStream, token: &str, view: &Arc<Mutex<View>>) -> Option<PhoneEvent> {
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
    let ok = query.split('&').any(|kv| kv == format!("t={}", token));
    if !ok { respond(&mut s, "403 Forbidden", "text/plain; charset=utf-8", "Scan the QR code in Asmo to connect.".as_bytes(), ""); return None; }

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

fn esc(s: &str) -> String { s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;") }

fn page(token: &str, v: &View) -> String {
    let files: String = v.shelf.iter().filter(|f| f.3.is_some()).map(|(id, _, name, size)| format!("<a class=\"f\" href=\"/dl/{}?t={}\">{}<span>{}</span></a>", id, token, esc(name), size.map(crate::data::fmt_size).unwrap_or_default())).collect();
    let files = if files.is_empty() { "<p class=\"m\">Drop files on Asmo's Shelf on your PC and they appear here.</p>".to_string() } else { files };
    let clip = if v.clip.is_empty() { "<p class=\"m\">Empty.</p>".to_string() } else { format!("<pre>{}</pre>", esc(&v.clip.chars().take(2000).collect::<String>())) };
    format!(r#"<!doctype html><html><head><meta name="viewport" content="width=device-width,initial-scale=1"><title>Asmo</title>
<style>body{{font-family:system-ui,sans-serif;background:#0c0c0e;color:#eee;margin:0 auto;padding:20px;max-width:560px}}
h1{{font-size:20px;margin:0 0 4px}}h2{{font-size:13px;color:#ff7a59;text-transform:uppercase;letter-spacing:.08em;margin:26px 0 10px}}
.m{{color:#999;font-size:14px}}.card{{background:#18181b;border-radius:16px;padding:16px}}
input[type=file]{{width:100%;padding:16px;border:2px dashed #444;border-radius:12px;box-sizing:border-box;color:#ccc}}
button{{background:#ff7a59;color:#111;border:0;border-radius:12px;padding:12px 18px;font-weight:700;font-size:15px;margin-top:10px;width:100%}}
.f{{display:flex;justify-content:space-between;gap:10px;padding:14px;background:#18181b;border-radius:12px;margin-bottom:8px;color:#eee;text-decoration:none;word-break:break-all}}
.f span{{color:#999;white-space:nowrap}}textarea{{width:100%;box-sizing:border-box;min-height:80px;background:#111;color:#eee;border:1px solid #333;border-radius:12px;padding:10px;font:inherit}}
pre{{white-space:pre-wrap;word-break:break-word;background:#111;border-radius:12px;padding:10px;font:13px ui-monospace,monospace;color:#ccc;max-height:180px;overflow:auto}}</style></head>
<body><h1>Asmo</h1><p class="m">Connected to your PC over Wi-Fi.</p>
<h2>Send to PC</h2><form class="card" method="post" action="/up?t={t}" enctype="multipart/form-data"><input type="file" name="f" multiple><button>Send files</button></form>
<form class="card" style="margin-top:10px" method="post" action="/text?t={t}" enctype="multipart/form-data"><textarea name="text" placeholder="Text or a link to put on the PC clipboard"></textarea><button>Send text</button></form>
<h2>Get from PC</h2>{files}
<h2>PC clipboard</h2>{clip}
</body></html>"#, t = token, files = files, clip = clip)
}
