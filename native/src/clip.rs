//! Clipboard text: read on WM_CLIPBOARDUPDATE (Windows tells us; nothing is polled) and write back.
use windows::Win32::Foundation::*;
use windows::Win32::System::DataExchange::*;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Ole::CF_UNICODETEXT;

pub fn listen(hwnd: HWND) { unsafe { let _ = AddClipboardFormatListener(hwnd); } }

pub fn read(hwnd: HWND) -> Option<String> {
    unsafe {
        if IsClipboardFormatAvailable(CF_UNICODETEXT.0 as u32).is_err() { return None; }
        // another app may hold the clipboard for a moment
        let mut opened = false;
        for _ in 0..5 { if OpenClipboard(hwnd).is_ok() { opened = true; break; } std::thread::sleep(std::time::Duration::from_millis(20)); }
        if !opened { return None; }
        let mut out = None;
        if let Ok(h) = GetClipboardData(CF_UNICODETEXT.0 as u32) {
            let g = HGLOBAL(h.0);
            let p = GlobalLock(g) as *const u16;
            if !p.is_null() {
                let max = GlobalSize(g) / 2;
                let mut n = 0usize;
                while n < max && *p.add(n) != 0 { n += 1; }
                out = Some(String::from_utf16_lossy(std::slice::from_raw_parts(p, n)));
                let _ = GlobalUnlock(g);
            }
        }
        let _ = CloseClipboard();
        out
    }
}

pub fn write(hwnd: HWND, text: &str) -> bool {
    let w: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        if OpenClipboard(hwnd).is_err() { return false; }
        let _ = EmptyClipboard();
        let mut ok = false;
        if let Ok(g) = GlobalAlloc(GMEM_MOVEABLE, w.len() * 2) {
            let p = GlobalLock(g) as *mut u16;
            if !p.is_null() {
                std::ptr::copy_nonoverlapping(w.as_ptr(), p, w.len());
                let _ = GlobalUnlock(g);
                ok = SetClipboardData(CF_UNICODETEXT.0 as u32, HANDLE(g.0)).is_ok();
            }
        }
        let _ = CloseClipboard();
        ok
    }
}
