//! Windows notifications in the notch: reads the notifications other apps show (with your permission)
//! and passes them to the window. Windows only sends change events to Store apps, so this checks every
//! 1.5 seconds on a background thread instead (a very small call).
use std::collections::{HashMap, HashSet};
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use windows::Foundation::Size;
use windows::Storage::Streams::DataReader;
use windows::UI::Notifications::Management::{UserNotificationListener, UserNotificationListenerAccessStatus};
use windows::UI::Notifications::{KnownNotificationBindings, NotificationKinds, UserNotification};
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

#[derive(Clone)]
pub struct Notif { pub id: u32, pub app: String, pub aumid: String, pub title: String, pub body: String, pub time_ms: i64 }

#[derive(Clone, Copy, PartialEq)]
pub enum Access { Checking, Allowed, Denied, Unsupported }

pub struct State {
    pub access: Access,
    pub items: Vec<Notif>,           // newest first
    pub fresh: Vec<Notif>,           // arrived since the window last looked: these pop up
    pub logos: HashMap<String, Option<Vec<u8>>>, // app id -> logo picture
}
pub type Shared = Arc<Mutex<State>>;

pub enum Cmd { Remove(u32), Clear, Retry }

pub fn new_state() -> Shared { Arc::new(Mutex::new(State { access: Access::Checking, items: Vec::new(), fresh: Vec::new(), logos: HashMap::new() })) }

/// Ask Windows for access, on the window's thread so Windows can show its question. This never waits:
/// if Windows has to ask you, the answer arrives later and is stored in `state` (then `msg` is posted).
pub fn request_access(state: &Shared, hwnd: isize, msg: u32) {
    use windows::Foundation::{AsyncOperationCompletedHandler, AsyncStatus};
    let set = |a: Access| { if let Ok(mut s) = state.lock() { s.access = a; } };
    let Ok(l) = UserNotificationListener::Current() else { set(Access::Unsupported); return };
    match l.GetAccessStatus() {
        Ok(UserNotificationListenerAccessStatus::Allowed) => set(Access::Allowed),
        Ok(UserNotificationListenerAccessStatus::Denied) => set(Access::Denied),
        Ok(_) => {
            set(Access::Checking);
            let Ok(op) = l.RequestAccessAsync() else { set(Access::Unsupported); return };
            let st = state.clone();
            let _ = op.SetCompleted(&AsyncOperationCompletedHandler::new(move |op, status| {
                let a = if status == AsyncStatus::Completed {
                    match op.as_ref().map(|o| o.GetResults()) { Some(Ok(UserNotificationListenerAccessStatus::Allowed)) => Access::Allowed, _ => Access::Denied }
                } else { Access::Unsupported };
                if let Ok(mut s) = st.lock() { s.access = a; }
                unsafe { let _ = PostMessageW(HWND(hwnd as _), msg, WPARAM(0), LPARAM(0)); }
                Ok(())
            }));
        }
        Err(_) => set(Access::Unsupported),
    }
}

fn read_logo(n: &UserNotification) -> Option<Vec<u8>> {
    let disp = n.AppInfo().ok()?.DisplayInfo().ok()?;
    let r = disp.GetLogo(Size { Width: 64.0, Height: 64.0 }).ok()?;
    let stream = r.OpenReadAsync().ok()?.get().ok()?;
    let size = stream.Size().ok()? as u32;
    if size == 0 || size > 2 * 1024 * 1024 { return None; }
    let reader = DataReader::CreateDataReader(&stream.GetInputStreamAt(0).ok()?).ok()?;
    reader.LoadAsync(size).ok()?.get().ok()?;
    let mut buf = vec![0u8; size as usize];
    reader.ReadBytes(&mut buf).ok()?;
    Some(buf)
}

fn read(n: &UserNotification) -> Option<Notif> {
    let id = n.Id().ok()?;
    let info = n.AppInfo().ok();
    let app = info.as_ref().and_then(|i| i.DisplayInfo().ok()).and_then(|d| d.DisplayName().ok()).map(|h| h.to_string()).unwrap_or_else(|| "App".into());
    let aumid = info.as_ref().and_then(|i| i.AppUserModelId().ok()).map(|h| h.to_string()).unwrap_or_default();
    let mut texts: Vec<String> = Vec::new();
    if let Ok(binding) = n.Notification().and_then(|x| x.Visual()).and_then(|v| v.GetBinding(&KnownNotificationBindings::ToastGeneric()?)) {
        if let Ok(list) = binding.GetTextElements() {
            for t in list { if let Ok(s) = t.Text() { let s = s.to_string(); if !s.trim().is_empty() { texts.push(s); } } }
        }
    }
    let title = texts.first().cloned().unwrap_or_default();
    let body = texts.iter().skip(1).cloned().collect::<Vec<_>>().join(" · ");
    let time_ms = n.CreationTime().map(|t| (t.UniversalTime - 116_444_736_000_000_000) / 10_000).unwrap_or_else(|_| crate::media::now_ms());
    Some(Notif { id, app, aumid, title, body, time_ms })
}

/// Start watching (reading begins once access is allowed).
pub fn spawn(state: Shared, rx: Receiver<Cmd>, hwnd: isize, msg: u32) {
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let post = || { let _ = PostMessageW(HWND(hwnd as _), msg, WPARAM(0), LPARAM(0)); };
        let mut seen: HashSet<u32> = HashSet::new();
        let mut first = true;
        loop {
            match rx.recv_timeout(Duration::from_millis(1500)) {
                Ok(cmd) => {
                    if let Ok(l) = UserNotificationListener::Current() {
                        match cmd {
                            Cmd::Remove(id) => { let _ = l.RemoveNotification(id); }
                            Cmd::Clear => { let _ = l.ClearNotifications(); }
                            Cmd::Retry => {
                                let a = match l.GetAccessStatus() { Ok(UserNotificationListenerAccessStatus::Allowed) => Access::Allowed, Ok(_) => Access::Denied, Err(_) => Access::Unsupported };
                                if let Ok(mut s) = state.lock() { s.access = a; }
                                post();
                            }
                        }
                    }
                }
                Err(RecvTimeoutError::Disconnected) => return,
                Err(RecvTimeoutError::Timeout) => {}
            }
            if state.lock().map(|s| s.access != Access::Allowed).unwrap_or(true) { continue; }
            let Ok(l) = UserNotificationListener::Current() else { continue };
            let Ok(list) = l.GetNotificationsAsync(NotificationKinds::Toast).and_then(|op| op.get()) else { continue };
            let mut now_items = Vec::new();
            let mut fresh = Vec::new();
            let mut logos = Vec::new();
            for n in list {
                let Some(x) = read(&n) else { continue };
                if !seen.contains(&x.id) {
                    seen.insert(x.id);
                    // on the first look, everything already there is history, not something new to pop up
                    if !first && crate::media::now_ms() - x.time_ms < 60_000 { fresh.push(x.clone()); }
                    let need = state.lock().map(|s| !s.logos.contains_key(&x.aumid)).unwrap_or(false);
                    if need { logos.push((x.aumid.clone(), read_logo(&n))); }
                }
                now_items.push(x);
            }
            first = false;
            now_items.sort_by(|a, b| b.time_ms.cmp(&a.time_ms));
            let live: HashSet<u32> = now_items.iter().map(|x| x.id).collect();
            seen.retain(|id| live.contains(id));
            let changed = {
                let mut s = match state.lock() { Ok(s) => s, Err(_) => return };
                for (k, v) in logos { s.logos.insert(k, v); }
                let ch = !fresh.is_empty() || s.items.len() != now_items.len() || s.items.iter().zip(&now_items).any(|(a, b)| a.id != b.id);
                s.items = now_items;
                s.fresh.extend(fresh);
                ch
            };
            if changed { post(); }
        }
    });
}
