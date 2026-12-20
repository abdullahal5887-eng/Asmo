//! Now playing: Windows' media sessions (Spotify, browsers, any app in the volume flyout), on a background thread.
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use windows::Media::Control::*;
use windows::Storage::Streams::DataReader;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

#[derive(Clone, Default)]
pub struct Media {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub playing: bool,
    pub position: f64,   // seconds, as last reported
    pub duration: f64,
    pub updated_ms: i64, // unix ms when `position` was true
    pub art: Option<Vec<u8>>,
    pub art_gen: u32,    // bumps when the art changes
}
impl Media {
    pub fn key(&self) -> String { format!("{}|{}", self.title, self.artist) }
    pub fn has(&self) -> bool { !self.title.is_empty() || !self.artist.is_empty() }
    /// Position now, counting forward while playing (most players report it only now and then).
    pub fn pos_now(&self) -> f64 {
        let mut p = self.position;
        if self.playing && self.updated_ms > 0 { p += (now_ms() - self.updated_ms) as f64 / 1000.0; }
        if self.duration > 0.0 { p.min(self.duration).max(0.0) } else { p.max(0.0) }
    }
}

pub enum Cmd { Toggle, Next, Prev, Seek(f64) }

pub fn now_ms() -> i64 { SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as i64).unwrap_or(0) }
fn filetime_to_unix_ms(t: i64) -> i64 { (t - 116_444_736_000_000_000) / 10_000 }

pub fn spawn(shared: Arc<Mutex<Media>>, rx: Receiver<Cmd>, hwnd: isize, msg: u32) {
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let mgr = loop {
            match GlobalSystemMediaTransportControlsSessionManager::RequestAsync().and_then(|op| op.get()) {
                Ok(m) => break m,
                Err(_) => std::thread::sleep(Duration::from_secs(5)),
            }
        };
        let mut last_key = String::new();
        let mut art_gen = 0u32;
        loop {
            // commands
            match rx.recv_timeout(Duration::from_millis(900)) {
                Ok(cmd) => {
                    if let Ok(s) = mgr.GetCurrentSession() {
                        let _ = match cmd {
                            Cmd::Toggle => s.TryTogglePlayPauseAsync().map(|_| ()),
                            Cmd::Next => s.TrySkipNextAsync().map(|_| ()),
                            Cmd::Prev => s.TrySkipPreviousAsync().map(|_| ()),
                            Cmd::Seek(sec) => s.TryChangePlaybackPositionAsync((sec * 10_000_000.0) as i64).map(|_| ()),
                        };
                    }
                    std::thread::sleep(Duration::from_millis(250));
                }
                Err(RecvTimeoutError::Disconnected) => return,
                Err(RecvTimeoutError::Timeout) => {}
            }
            // state
            let mut m = Media::default();
            if let Ok(s) = mgr.GetCurrentSession() {
                if let Ok(p) = s.TryGetMediaPropertiesAsync().and_then(|op| op.get()) {
                    m.title = p.Title().map(|h| h.to_string()).unwrap_or_default();
                    m.artist = p.Artist().map(|h| h.to_string()).unwrap_or_default();
                    m.album = p.AlbumTitle().map(|h| h.to_string()).unwrap_or_default();
                    if let Ok(info) = s.GetPlaybackInfo() {
                        m.playing = info.PlaybackStatus().map(|st| st == GlobalSystemMediaTransportControlsSessionPlaybackStatus::Playing).unwrap_or(false);
                    }
                    if let Ok(tl) = s.GetTimelineProperties() {
                        let pos = tl.Position().map(|t| t.Duration).unwrap_or(0) as f64 / 1e7;
                        let start = tl.StartTime().map(|t| t.Duration).unwrap_or(0) as f64 / 1e7;
                        let end = tl.EndTime().map(|t| t.Duration).unwrap_or(0) as f64 / 1e7;
                        m.position = pos;
                        m.duration = (end - start).max(0.0);
                        m.updated_ms = tl.LastUpdatedTime().map(|t| filetime_to_unix_ms(t.UniversalTime)).unwrap_or(0);
                    }
                    let key = m.key();
                    if key != last_key && m.has() {
                        last_key = key;
                        art_gen += 1;
                        m.art = read_thumb(&p);
                    } else {
                        m.art = shared.lock().map(|g| g.art.clone()).unwrap_or(None);
                    }
                    m.art_gen = art_gen;
                }
            }
            if !m.has() { last_key.clear(); }
            let changed = {
                let mut g = match shared.lock() { Ok(g) => g, Err(_) => return };
                let ch = g.key() != m.key() || g.playing != m.playing || g.art_gen != m.art_gen || (g.position - m.position).abs() > 2.5 || (g.duration - m.duration).abs() > 1.0;
                *g = m;
                ch
            };
            if changed { let _ = PostMessageW(HWND(hwnd as _), msg, WPARAM(0), LPARAM(0)); }
        }
    });
}

unsafe fn read_thumb(p: &GlobalSystemMediaTransportControlsSessionMediaProperties) -> Option<Vec<u8>> {
    let r = p.Thumbnail().ok()?;
    let stream = r.OpenReadAsync().ok()?.get().ok()?;
    let size = stream.Size().ok()? as u32;
    if size == 0 || size > 8 * 1024 * 1024 { return None; }
    let input = stream.GetInputStreamAt(0).ok()?;
    let reader = DataReader::CreateDataReader(&input).ok()?;
    reader.LoadAsync(size).ok()?.get().ok()?;
    let mut buf = vec![0u8; size as usize];
    reader.ReadBytes(&mut buf).ok()?;
    Some(buf)
}
