//! Drag and drop: files dragged onto the notch land on the shelf, and shelf files can be dragged out to any app.
use std::sync::{Arc, Mutex};
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Ole::*;
use windows::Win32::System::SystemServices::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

/// What the window learns from a drag: entered (open the shelf) or dropped (these paths).
pub enum DropEvent { Enter, Leave, Drop(Vec<String>) }

#[implement(IDropTarget)]
pub struct Target { pub hwnd: isize, pub msg: u32, pub events: Arc<Mutex<Vec<DropEvent>>> }

impl Target {
    fn post(&self, e: DropEvent) {
        if let Ok(mut q) = self.events.lock() { q.push(e); }
        unsafe { let _ = PostMessageW(HWND(self.hwnd as _), self.msg, WPARAM(0), LPARAM(0)); }
    }
}

fn has_files(obj: Option<&IDataObject>) -> bool {
    let Some(o) = obj else { return false };
    let f = hdrop_format();
    unsafe { o.QueryGetData(&f).is_ok() }
}
fn hdrop_format() -> FORMATETC {
    FORMATETC { cfFormat: CF_HDROP.0, ptd: std::ptr::null_mut(), dwAspect: DVASPECT_CONTENT.0, lindex: -1, tymed: TYMED_HGLOBAL.0 as u32 }
}
fn paths(obj: &IDataObject) -> Vec<String> {
    let mut out = Vec::new();
    unsafe {
        let f = hdrop_format();
        if let Ok(mut m) = obj.GetData(&f) {
            let hdrop = HDROP(m.u.hGlobal.0);
            let n = DragQueryFileW(hdrop, u32::MAX, None);
            for i in 0..n {
                let len = DragQueryFileW(hdrop, i, None) as usize;
                let mut buf = vec![0u16; len + 1];
                DragQueryFileW(hdrop, i, Some(&mut buf));
                out.push(String::from_utf16_lossy(&buf[..len]));
            }
            ReleaseStgMedium(&mut m);
        }
    }
    out
}

impl IDropTarget_Impl for Target_Impl {
    fn DragEnter(&self, obj: Option<&IDataObject>, _keys: MODIFIERKEYS_FLAGS, _pt: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        let ok = has_files(obj);
        unsafe { *effect = if ok { DROPEFFECT_COPY } else { DROPEFFECT_NONE }; }
        if ok { self.post(DropEvent::Enter); }
        Ok(())
    }
    fn DragOver(&self, _keys: MODIFIERKEYS_FLAGS, _pt: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        unsafe { *effect = DROPEFFECT_COPY; }
        Ok(())
    }
    fn DragLeave(&self) -> Result<()> { self.post(DropEvent::Leave); Ok(()) }
    fn Drop(&self, obj: Option<&IDataObject>, _keys: MODIFIERKEYS_FLAGS, _pt: &POINTL, effect: *mut DROPEFFECT) -> Result<()> {
        unsafe { *effect = DROPEFFECT_COPY; }
        if let Some(o) = obj { let p = paths(o); if !p.is_empty() { self.post(DropEvent::Drop(p)); } }
        Ok(())
    }
}

pub fn register(hwnd: HWND, msg: u32, events: Arc<Mutex<Vec<DropEvent>>>) {
    let t: IDropTarget = Target { hwnd: hwnd.0 as isize, msg, events }.into();
    unsafe { let _ = RegisterDragDrop(hwnd, &t); }
    // RegisterDragDrop keeps its own reference
}

// ------------------------------------------------------------ dragging a shelf file out
#[implement(IDropSource)]
struct Source;
impl IDropSource_Impl for Source_Impl {
    fn QueryContinueDrag(&self, escape: BOOL, keys: MODIFIERKEYS_FLAGS) -> HRESULT {
        if escape.as_bool() { return DRAGDROP_S_CANCEL; }
        if keys.0 & MK_LBUTTON.0 == 0 { return DRAGDROP_S_DROP; }
        S_OK
    }
    fn GiveFeedback(&self, _effect: DROPEFFECT) -> HRESULT { DRAGDROP_S_USEDEFAULTCURSORS }
}

/// Start dragging a file (the same as dragging it out of Explorer). Returns when it's dropped or cancelled.
pub fn drag_out(path: &str) {
    let w: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let item: IShellItem = match SHCreateItemFromParsingName(PCWSTR(w.as_ptr()), None) { Ok(i) => i, Err(_) => return };
        let data: IDataObject = match item.BindToHandler(None, &BHID_DataObject) { Ok(d) => d, Err(_) => return };
        let src: IDropSource = Source.into();
        let mut effect = DROPEFFECT_NONE;
        let _ = DoDragDrop(&data, &src, DROPEFFECT_COPY | DROPEFFECT_MOVE | DROPEFFECT_LINK, &mut effect);
    }
}
