//! The wallpaper library: a folder of your own wallpapers (videos and pictures), with thumbnails made by Windows.
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::Shell::Common::COMDLG_FILTERSPEC;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

pub const VIDEO: [&str; 7] = ["mp4", "m4v", "mov", "wmv", "avi", "mkv", "webm"];
pub const IMAGE: [&str; 5] = ["jpg", "jpeg", "png", "bmp", "gif"];

#[derive(Clone)]
pub struct Entry { pub path: String, pub name: String, pub video: bool, pub size: u64 }

/// Thumbnails made in the background: path -> (width, height, BGRA pixels).
pub type Thumbs = Arc<Mutex<HashMap<String, Option<(u32, u32, Vec<u8>)>>>>;

pub fn folder() -> std::path::PathBuf {
    let base = unsafe {
        match SHGetKnownFolderPath(&FOLDERID_Videos, KF_FLAG_DEFAULT, None) {
            Ok(p) => { let s = p.to_string().unwrap_or_default(); CoTaskMemFree(Some(p.0 as _)); s }
            Err(_) => format!("{}\\Videos", std::env::var("USERPROFILE").unwrap_or_default()),
        }
    };
    std::path::Path::new(&base).join("Asmo Wallpapers")
}

pub fn kind_of(path: &str) -> Option<bool> {
    let ext = std::path::Path::new(path).extension()?.to_string_lossy().to_lowercase();
    if VIDEO.contains(&ext.as_str()) { Some(true) } else if IMAGE.contains(&ext.as_str()) { Some(false) } else { None }
}

/// Everything in the library folder, newest first.
pub fn scan() -> Vec<Entry> {
    let dir = folder();
    let _ = std::fs::create_dir_all(&dir);
    let mut v: Vec<(Entry, std::time::SystemTime)> = std::fs::read_dir(&dir).map(|rd| rd.flatten().filter_map(|e| {
        let p = e.path().display().to_string();
        let video = kind_of(&p)?;
        let md = e.metadata().ok()?;
        if md.is_dir() { return None; }
        let name = e.path().file_stem().map(|s| s.to_string_lossy().to_string()).unwrap_or_default();
        Some((Entry { path: p, name, video, size: md.len() }, md.modified().unwrap_or(std::time::UNIX_EPOCH)))
    }).collect()).unwrap_or_default();
    v.sort_by(|a, b| b.1.cmp(&a.1));
    v.into_iter().map(|x| x.0).collect()
}

fn unique(dir: &std::path::Path, name: &str) -> std::path::PathBuf {
    let p = dir.join(name);
    if !p.exists() { return p; }
    let (stem, ext) = match name.rfind('.') { Some(i) if i > 0 => (&name[..i], &name[i..]), _ => (name, "") };
    for i in 1.. { let q = dir.join(format!("{} ({}){}", stem, i, ext)); if !q.exists() { return q; } }
    p
}

/// Copy files into the library (in the background: videos can be big). Calls back with how many were added.
pub fn import(paths: Vec<String>, hwnd: isize, msg: u32, done: Arc<Mutex<Option<usize>>>) {
    std::thread::spawn(move || {
        let dir = folder();
        let _ = std::fs::create_dir_all(&dir);
        let mut n = 0;
        for p in paths {
            if kind_of(&p).is_none() { continue; }
            let src = std::path::Path::new(&p);
            if src.parent().map(|d| d == dir.as_path()).unwrap_or(false) { continue; } // already in the library
            let name = src.file_name().map(|s| s.to_string_lossy().to_string()).unwrap_or_else(|| "wallpaper".into());
            if std::fs::copy(src, unique(&dir, &name)).is_ok() { n += 1; }
        }
        if let Ok(mut d) = done.lock() { *d = Some(n); }
        unsafe { let _ = PostMessageW(HWND(hwnd as _), msg, WPARAM(0), LPARAM(0)); }
    });
}

/// Send a library file to the Recycle Bin (so it can be restored).
pub fn remove(path: &str) -> bool {
    let mut from: Vec<u16> = path.encode_utf16().collect();
    from.push(0); from.push(0); // double-null terminated list
    let mut op = SHFILEOPSTRUCTW { wFunc: FO_DELETE, pFrom: PCWSTR(from.as_ptr()), fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI).0 as u16, ..Default::default() };
    unsafe { SHFileOperationW(&mut op) == 0 }
}

/// Windows' own file picker, for choosing wallpapers to add.
pub fn pick_files() -> Vec<String> {
    let mut out = Vec::new();
    unsafe {
        let Ok(dlg) = CoCreateInstance::<_, IFileOpenDialog>(&FileOpenDialog, None, CLSCTX_INPROC_SERVER) else { return out };
        let _ = dlg.SetOptions(FOS_ALLOWMULTISELECT | FOS_FILEMUSTEXIST | FOS_FORCEFILESYSTEM);
        let _ = dlg.SetTitle(w!("Add wallpapers to Asmo"));
        let filters = [
            COMDLG_FILTERSPEC { pszName: w!("Wallpapers (videos and pictures)"), pszSpec: w!("*.mp4;*.m4v;*.mov;*.wmv;*.avi;*.mkv;*.webm;*.jpg;*.jpeg;*.png;*.bmp;*.gif") },
            COMDLG_FILTERSPEC { pszName: w!("Videos"), pszSpec: w!("*.mp4;*.m4v;*.mov;*.wmv;*.avi;*.mkv;*.webm") },
            COMDLG_FILTERSPEC { pszName: w!("Pictures"), pszSpec: w!("*.jpg;*.jpeg;*.png;*.bmp;*.gif") },
        ];
        let _ = dlg.SetFileTypes(&filters);
        use windows::Win32::UI::Input::KeyboardAndMouse::{keybd_event, KEYBD_EVENT_FLAGS, KEYEVENTF_KEYUP, VK_MENU};
        keybd_event(VK_MENU.0 as u8, 0, KEYBD_EVENT_FLAGS(0), 0);
        keybd_event(VK_MENU.0 as u8, 0, KEYEVENTF_KEYUP, 0);
        if dlg.Show(None).is_err() { return out; }
        let Ok(items) = dlg.GetResults() else { return out };
        let n = items.GetCount().unwrap_or(0);
        for i in 0..n {
            if let Ok(it) = items.GetItemAt(i) {
                if let Ok(p) = it.GetDisplayName(SIGDN_FILESYSPATH) { out.push(p.to_string().unwrap_or_default()); CoTaskMemFree(Some(p.0 as _)); }
            }
        }
    }
    out
}

/// Make thumbnails for the given files in the background; posts `msg` to `hwnd` as they arrive.
pub fn make_thumbs(paths: Vec<String>, thumbs: Thumbs, hwnd: isize, msg: u32) {
    let todo: Vec<String> = { let t = thumbs.lock().unwrap(); paths.into_iter().filter(|p| !t.contains_key(p)).collect() };
    if todo.is_empty() { return; }
    if let Ok(mut t) = thumbs.lock() { for p in &todo { t.insert(p.clone(), None); } } // mark as being made
    std::thread::spawn(move || unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        for p in todo {
            let img = thumb(&p);
            if let Ok(mut t) = thumbs.lock() { t.insert(p, img); }
            let _ = PostMessageW(HWND(hwnd as _), msg, WPARAM(0), LPARAM(0));
        }
        CoUninitialize();
    });
}

unsafe fn thumb(path: &str) -> Option<(u32, u32, Vec<u8>)> {
    let w: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
    let item: IShellItemImageFactory = SHCreateItemFromParsingName(PCWSTR(w.as_ptr()), None).ok()?;
    let hbm = item.GetImage(SIZE { cx: 240, cy: 135 }, SIIGBF_RESIZETOFIT | SIIGBF_BIGGERSIZEOK).ok()?;
    let mut bm = BITMAP::default();
    GetObjectW(hbm, std::mem::size_of::<BITMAP>() as i32, Some(&mut bm as *mut _ as *mut _));
    let (bw, bh) = (bm.bmWidth.max(1) as u32, bm.bmHeight.abs().max(1) as u32);
    let mut bi = BITMAPINFO { bmiHeader: BITMAPINFOHEADER { biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: bw as i32, biHeight: -(bh as i32), biPlanes: 1, biBitCount: 32, biCompression: BI_RGB.0, ..Default::default() }, ..Default::default() };
    let mut px = vec![0u8; (bw * bh * 4) as usize];
    let dc = GetDC(None);
    let lines = GetDIBits(dc, hbm, 0, bh, Some(px.as_mut_ptr() as *mut _), &mut bi, DIB_RGB_COLORS);
    ReleaseDC(None, dc);
    let _ = DeleteObject(hbm);
    if lines == 0 { return None; }
    // video thumbnails often come with no alpha at all: make them opaque
    if px.chunks(4).all(|c| c[3] == 0) { for c in px.chunks_mut(4) { c[3] = 255; } }
    Some((bw, bh, px))
}
