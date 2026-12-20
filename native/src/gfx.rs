//! Drawing: Direct2D into a 32-bit DIB that is shown with UpdateLayeredWindow (per-pixel alpha).
//! Fully transparent pixels let the mouse through, so only the island itself is clickable.
use std::collections::HashMap;
use windows::core::*;
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;
use windows::Win32::UI::WindowsAndMessaging::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct R { pub x: f32, pub y: f32, pub w: f32, pub h: f32 }
impl R {
    pub const fn new(x: f32, y: f32, w: f32, h: f32) -> R { R { x, y, w, h } }
    pub fn contains(&self, px: f32, py: f32) -> bool { px >= self.x && py >= self.y && px < self.x + self.w && py < self.y + self.h }
    pub fn inset(&self, d: f32) -> R { R::new(self.x + d, self.y + d, self.w - 2.0 * d, self.h - 2.0 * d) }
    pub fn right(&self) -> f32 { self.x + self.w }
    pub fn bottom(&self) -> f32 { self.y + self.h }
    pub fn cx(&self) -> f32 { self.x + self.w / 2.0 }
    pub fn cy(&self) -> f32 { self.y + self.h / 2.0 }
    fn d2(&self) -> D2D_RECT_F { D2D_RECT_F { left: self.x, top: self.y, right: self.x + self.w, bottom: self.y + self.h } }
}

/// 0xRRGGBB plus alpha 0..1
#[derive(Clone, Copy)]
pub struct C(pub u32, pub f32);
impl C {
    pub const fn rgb(v: u32) -> C { C(v, 1.0) }
    pub fn a(self, a: f32) -> C { C(self.0, self.1 * a) }
    fn d2(self) -> D2D1_COLOR_F {
        D2D1_COLOR_F { r: ((self.0 >> 16) & 255) as f32 / 255.0, g: ((self.0 >> 8) & 255) as f32 / 255.0, b: (self.0 & 255) as f32 / 255.0, a: self.1 }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Align { Left, Center, Right }

pub struct Gfx {
    factory: ID2D1Factory,
    dw: IDWriteFactory,
    wic: IWICImagingFactory,
    rt: ID2D1DCRenderTarget,
    brush: ID2D1SolidColorBrush,
    round: ID2D1StrokeStyle,
    formats: HashMap<(u32, u32, Align, bool), IDWriteTextFormat>,
    ellipsis: HashMap<(u32, u32, Align, bool), IDWriteInlineObject>,
    // backing surface
    mem_dc: HDC,
    dib: HBITMAP,
    old: HGDIOBJ,
    pub px_w: i32,
    pub px_h: i32,
    pub scale: f32,
    /// multiplies the alpha of everything drawn (used to fade content in and out)
    pub alpha: f32,
}

impl Gfx {
    pub unsafe fn new() -> Result<Gfx> {
        let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
        let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let props = D2D1_RENDER_TARGET_PROPERTIES {
            r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE, // no GPU surfaces: keeps memory small and predictable
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            dpiX: 96.0, dpiY: 96.0,
            usage: D2D1_RENDER_TARGET_USAGE_NONE,
            minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
        };
        let rt = factory.CreateDCRenderTarget(&props)?;
        rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
        let brush = rt.CreateSolidColorBrush(&C::rgb(0).d2(), None)?;
        let round = factory.CreateStrokeStyle(&D2D1_STROKE_STYLE_PROPERTIES {
            startCap: D2D1_CAP_STYLE_ROUND, endCap: D2D1_CAP_STYLE_ROUND, dashCap: D2D1_CAP_STYLE_ROUND,
            lineJoin: D2D1_LINE_JOIN_ROUND, miterLimit: 10.0, dashStyle: D2D1_DASH_STYLE_SOLID, dashOffset: 0.0,
        }, None)?;
        let screen = GetDC(None);
        let mem_dc = CreateCompatibleDC(screen);
        ReleaseDC(None, screen);
        Ok(Gfx { factory, dw, wic, rt, brush, round, formats: HashMap::new(), ellipsis: HashMap::new(), mem_dc, dib: HBITMAP::default(), old: HGDIOBJ::default(), px_w: 0, px_h: 0, scale: 1.0, alpha: 1.0 })
    }

    /// Make sure the backing bitmap is `w`x`h` DIPs at `scale`.
    pub unsafe fn resize(&mut self, w: f32, h: f32, scale: f32) -> Result<()> {
        let pw = (w * scale).ceil() as i32;
        let ph = (h * scale).ceil() as i32;
        if pw == self.px_w && ph == self.px_h && (scale - self.scale).abs() < 0.001 && !self.dib.is_invalid() { return Ok(()); }
        if !self.dib.is_invalid() {
            SelectObject(self.mem_dc, self.old);
            let _ = DeleteObject(self.dib);
        }
        let bi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32, biWidth: pw, biHeight: -ph, biPlanes: 1, biBitCount: 32,
                biCompression: BI_RGB.0, ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = std::ptr::null_mut();
        self.dib = CreateDIBSection(self.mem_dc, &bi, DIB_RGB_COLORS, &mut bits, None, 0)?;
        self.old = SelectObject(self.mem_dc, self.dib);
        self.px_w = pw; self.px_h = ph; self.scale = scale;
        self.rt.SetDpi(96.0 * scale, 96.0 * scale);
        let rc = RECT { left: 0, top: 0, right: pw, bottom: ph };
        self.rt.BindDC(self.mem_dc, &rc)?;
        Ok(())
    }

    pub unsafe fn begin(&self) {
        self.rt.BeginDraw();
        self.rt.Clear(Some(&C(0, 0.0).d2()));
    }
    pub unsafe fn end(&self) -> Result<()> { self.rt.EndDraw(None, None) }

    /// Show the bitmap on screen at physical pixel position (x, y).
    pub unsafe fn present(&self, hwnd: HWND, x: i32, y: i32) {
        let screen = GetDC(None);
        let pos = POINT { x, y };
        let size = SIZE { cx: self.px_w, cy: self.px_h };
        let src = POINT { x: 0, y: 0 };
        let blend = BLENDFUNCTION { BlendOp: AC_SRC_OVER as u8, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: AC_SRC_ALPHA as u8 };
        let _ = UpdateLayeredWindow(hwnd, screen, Some(&pos), Some(&size), self.mem_dc, Some(&src), COLORREF(0), Some(&blend), ULW_ALPHA);
        ReleaseDC(None, screen);
    }

    /// Copy the bitmap into a normal (non-layered) window's DC, for WM_PAINT.
    pub unsafe fn blit(&self, hdc: HDC) {
        let _ = BitBlt(hdc, 0, 0, self.px_w, self.px_h, self.mem_dc, 0, 0, SRCCOPY);
    }

    // ------------------------------------------------------------ shapes
    fn set(&self, c: C) { unsafe { self.brush.SetColor(&c.a(self.alpha).d2()); } }
    pub fn translate(&self, dx: f32, dy: f32) {
        unsafe { self.rt.SetTransform(&Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: dx, M32: dy }); }
    }
    pub fn rect(&self, r: R, c: C) { self.set(c); unsafe { self.rt.FillRectangle(&r.d2(), &self.brush); } }
    pub fn rrect(&self, r: R, rad: f32, c: C) {
        self.set(c);
        unsafe { self.rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r.d2(), radiusX: rad, radiusY: rad }, &self.brush); }
    }
    pub fn rrect_line(&self, r: R, rad: f32, c: C, width: f32) {
        self.set(c);
        unsafe { self.rt.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r.d2(), radiusX: rad, radiusY: rad }, &self.brush, width, None); }
    }
    pub fn circle(&self, x: f32, y: f32, rad: f32, c: C) {
        self.set(c);
        unsafe { self.rt.FillEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { x, y }, radiusX: rad, radiusY: rad }, &self.brush); }
    }
    pub fn ellipse(&self, x: f32, y: f32, rx: f32, ry: f32, c: C) {
        self.set(c);
        unsafe { self.rt.FillEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { x, y }, radiusX: rx, radiusY: ry }, &self.brush); }
    }
    pub fn ring(&self, x: f32, y: f32, rad: f32, c: C, width: f32) {
        self.set(c);
        unsafe { self.rt.DrawEllipse(&D2D1_ELLIPSE { point: D2D_POINT_2F { x, y }, radiusX: rad, radiusY: rad }, &self.brush, width, None); }
    }
    pub fn line(&self, x0: f32, y0: f32, x1: f32, y1: f32, c: C, width: f32) {
        self.set(c);
        unsafe { self.rt.DrawLine(D2D_POINT_2F { x: x0, y: y0 }, D2D_POINT_2F { x: x1, y: y1 }, &self.brush, width, &self.round); }
    }
    /// Open poly-line with round caps and joins (used for the line icons).
    pub fn poly(&self, pts: &[(f32, f32)], c: C, width: f32) {
        if pts.len() < 2 { return; }
        unsafe {
            if let Ok(g) = self.factory.CreatePathGeometry() {
                if let Ok(s) = g.Open() {
                    s.BeginFigure(D2D_POINT_2F { x: pts[0].0, y: pts[0].1 }, D2D1_FIGURE_BEGIN_HOLLOW);
                    for p in &pts[1..] { s.AddLine(D2D_POINT_2F { x: p.0, y: p.1 }); }
                    s.EndFigure(D2D1_FIGURE_END_OPEN);
                    let _ = s.Close();
                    self.set(c);
                    self.rt.DrawGeometry(&g, &self.brush, width, &self.round);
                }
            }
        }
    }
    /// Filled polygon.
    pub fn fill_poly(&self, pts: &[(f32, f32)], c: C) {
        if pts.len() < 3 { return; }
        unsafe {
            if let Ok(g) = self.factory.CreatePathGeometry() {
                if let Ok(s) = g.Open() {
                    s.BeginFigure(D2D_POINT_2F { x: pts[0].0, y: pts[0].1 }, D2D1_FIGURE_BEGIN_FILLED);
                    for p in &pts[1..] { s.AddLine(D2D_POINT_2F { x: p.0, y: p.1 }); }
                    s.EndFigure(D2D1_FIGURE_END_CLOSED);
                    let _ = s.Close();
                    self.set(c);
                    self.rt.FillGeometry(&g, &self.brush, None);
                }
            }
        }
    }
    /// Arc from angle a0 sweeping `sweep` degrees clockwise (0 = 12 o'clock).
    pub fn arc(&self, cx: f32, cy: f32, rad: f32, a0: f32, sweep: f32, c: C, width: f32) {
        if sweep <= 0.01 { return; }
        if sweep >= 359.9 { self.ring(cx, cy, rad, c, width); return; }
        let pt = |a: f32| { let t = (a - 90.0).to_radians(); D2D_POINT_2F { x: cx + rad * t.cos(), y: cy + rad * t.sin() } };
        unsafe {
            if let Ok(g) = self.factory.CreatePathGeometry() {
                if let Ok(s) = g.Open() {
                    s.BeginFigure(pt(a0), D2D1_FIGURE_BEGIN_HOLLOW);
                    s.AddArc(&D2D1_ARC_SEGMENT {
                        point: pt(a0 + sweep), size: D2D_SIZE_F { width: rad, height: rad }, rotationAngle: 0.0,
                        sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE,
                        arcSize: if sweep > 180.0 { D2D1_ARC_SIZE_LARGE } else { D2D1_ARC_SIZE_SMALL },
                    });
                    s.EndFigure(D2D1_FIGURE_END_OPEN);
                    let _ = s.Close();
                    self.set(c);
                    self.rt.DrawGeometry(&g, &self.brush, width, &self.round);
                }
            }
        }
    }
    /// The island: square top corners, rounded bottom corners.
    /// The island's outline: square top corners, rounded bottom corners.
    fn island_geom(&self, r: R, rad: f32) -> Option<ID2D1PathGeometry> {
        let rad = rad.min(r.h / 2.0).min(r.w / 2.0);
        unsafe {
            let g = self.factory.CreatePathGeometry().ok()?;
            let s = g.Open().ok()?;
            let p = |x: f32, y: f32| D2D_POINT_2F { x, y };
            s.BeginFigure(p(r.x, r.y), D2D1_FIGURE_BEGIN_FILLED);
            s.AddLine(p(r.right(), r.y));
            s.AddLine(p(r.right(), r.bottom() - rad));
            s.AddArc(&D2D1_ARC_SEGMENT { point: p(r.right() - rad, r.bottom()), size: D2D_SIZE_F { width: rad, height: rad }, rotationAngle: 0.0, sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE, arcSize: D2D1_ARC_SIZE_SMALL });
            s.AddLine(p(r.x + rad, r.bottom()));
            s.AddArc(&D2D1_ARC_SEGMENT { point: p(r.x, r.bottom() - rad), size: D2D_SIZE_F { width: rad, height: rad }, rotationAngle: 0.0, sweepDirection: D2D1_SWEEP_DIRECTION_CLOCKWISE, arcSize: D2D1_ARC_SIZE_SMALL });
            s.EndFigure(D2D1_FIGURE_END_CLOSED);
            s.Close().ok()?;
            Some(g)
        }
    }
    pub fn island(&self, r: R, rad: f32, c: C) {
        if let Some(g) = self.island_geom(r, rad) { self.set(c); unsafe { self.rt.FillGeometry(&g, &self.brush, None); } }
    }
    /// A thin edge just inside the island (the glass theme's light rim).
    pub fn island_line(&self, r: R, rad: f32, c: C, width: f32) {
        let r = R::new(r.x + width / 2.0, r.y - 2.0, r.w - width, r.h + 2.0 - width / 2.0);
        if let Some(g) = self.island_geom(r, rad) { self.set(c); unsafe { self.rt.DrawGeometry(&g, &self.brush, width, None); } }
    }
    fn gradient(&self, x0: f32, y0: f32, x1: f32, y1: f32, stops: &[(f32, C)]) -> Option<ID2D1LinearGradientBrush> {
        unsafe {
            let st: Vec<D2D1_GRADIENT_STOP> = stops.iter().map(|(p, c)| D2D1_GRADIENT_STOP { position: *p, color: c.a(self.alpha).d2() }).collect();
            let coll = self.rt.CreateGradientStopCollection(&st, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP).ok()?;
            let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES { startPoint: D2D_POINT_2F { x: x0, y: y0 }, endPoint: D2D_POINT_2F { x: x1, y: y1 } };
            self.rt.CreateLinearGradientBrush(&props, None, &coll).ok()
        }
    }
    /// Fill the island with a top-to-bottom gradient (the glass sheen).
    pub fn island_grad(&self, r: R, rad: f32, stops: &[(f32, C)]) {
        if let (Some(g), Some(b)) = (self.island_geom(r, rad), self.gradient(r.x, r.y, r.x, r.bottom(), stops)) {
            unsafe { self.rt.FillGeometry(&g, &b, None); }
        }
    }
    /// Rounded rectangle with a top-to-bottom gradient.
    pub fn rrect_grad(&self, r: R, rad: f32, stops: &[(f32, C)]) {
        if let Some(b) = self.gradient(r.x, r.y, r.x, r.bottom(), stops) {
            unsafe { self.rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r.d2(), radiusX: rad, radiusY: rad }, &b); }
        }
    }
    pub fn clip(&self, r: R) { unsafe { self.rt.PushAxisAlignedClip(&r.d2(), D2D1_ANTIALIAS_MODE_PER_PRIMITIVE); } }
    pub fn unclip(&self) { unsafe { self.rt.PopAxisAlignedClip(); } }

    // ------------------------------------------------------------ text
    fn format(&mut self, size: f32, weight: u32, align: Align, wrap: bool) -> Option<IDWriteTextFormat> {
        let key = ((size * 10.0) as u32, weight, align, wrap);
        if let Some(f) = self.formats.get(&key) { return Some(f.clone()); }
        unsafe {
            let f = self.dw.CreateTextFormat(w!("Segoe UI"), None, DWRITE_FONT_WEIGHT(weight as i32), DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!("en-us")).ok()?;
            let _ = f.SetTextAlignment(match align { Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING, Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER, Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING });
            let _ = f.SetParagraphAlignment(if wrap { DWRITE_PARAGRAPH_ALIGNMENT_NEAR } else { DWRITE_PARAGRAPH_ALIGNMENT_CENTER });
            let _ = f.SetWordWrapping(if wrap { DWRITE_WORD_WRAPPING_WRAP } else { DWRITE_WORD_WRAPPING_NO_WRAP });
            if !wrap {
                if let Ok(sign) = self.dw.CreateEllipsisTrimmingSign(&f) {
                    let trim = DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 };
                    let _ = f.SetTrimming(&trim, &sign);
                    self.ellipsis.insert(key, sign);
                }
            }
            self.formats.insert(key, f.clone());
            Some(f)
        }
    }
    /// Single line of text, vertically centred in `r`, trimmed with "…".
    pub fn text(&mut self, s: &str, r: R, size: f32, weight: u32, c: C, align: Align) {
        if s.is_empty() || r.w <= 1.0 { return; }
        if let Some(f) = self.format(size, weight, align, false) {
            let w: Vec<u16> = s.encode_utf16().collect();
            self.set(c);
            unsafe { self.rt.DrawText(&w, &f, &r.d2(), &self.brush, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL); }
        }
    }
    /// Wrapped text from the top of `r`.
    pub fn text_wrap(&mut self, s: &str, r: R, size: f32, weight: u32, c: C, align: Align) {
        if s.is_empty() { return; }
        if let Some(f) = self.format(size, weight, align, true) {
            let w: Vec<u16> = s.encode_utf16().collect();
            self.set(c);
            unsafe { self.rt.DrawText(&w, &f, &r.d2(), &self.brush, D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL); }
        }
    }
    /// Width of a single line of text.
    pub fn measure(&mut self, s: &str, size: f32, weight: u32) -> f32 {
        let f = match self.format(size, weight, Align::Left, false) { Some(f) => f, None => return 0.0 };
        let w: Vec<u16> = s.encode_utf16().collect();
        unsafe {
            if let Ok(l) = self.dw.CreateTextLayout(&w, &f, 4000.0, 200.0) {
                let mut m = DWRITE_TEXT_METRICS::default();
                if l.GetMetrics(&mut m).is_ok() { return m.widthIncludingTrailingWhitespace; }
            }
        }
        0.0
    }
    /// Height of wrapped text in a box `width` wide.
    pub fn measure_wrap(&mut self, s: &str, width: f32, size: f32, weight: u32) -> f32 {
        let f = match self.format(size, weight, Align::Left, true) { Some(f) => f, None => return 0.0 };
        let w: Vec<u16> = s.encode_utf16().collect();
        unsafe {
            if let Ok(l) = self.dw.CreateTextLayout(&w, &f, width, 10000.0) {
                let mut m = DWRITE_TEXT_METRICS::default();
                if l.GetMetrics(&mut m).is_ok() { return m.height; }
            }
        }
        size * 1.4
    }

    // ------------------------------------------------------------ images
    /// Decode a PNG/JPEG (album art) into a bitmap no bigger than `max` pixels.
    pub fn image(&self, bytes: &[u8], max: u32) -> Option<ID2D1Bitmap> {
        unsafe {
            let stream = self.wic.CreateStream().ok()?;
            stream.InitializeFromMemory(bytes).ok()?;
            let dec = self.wic.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand).ok()?;
            let frame = dec.GetFrame(0).ok()?;
            let (mut w, mut h) = (0u32, 0u32);
            frame.GetSize(&mut w, &mut h).ok()?;
            let k = (max as f32 / w.max(h).max(1) as f32).min(1.0);
            let scaler = self.wic.CreateBitmapScaler().ok()?;
            scaler.Initialize(&frame, ((w as f32 * k) as u32).max(1), ((h as f32 * k) as u32).max(1), WICBitmapInterpolationModeFant).ok()?;
            let conv = self.wic.CreateFormatConverter().ok()?;
            conv.Initialize(&scaler, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeMedianCut).ok()?;
            self.rt.CreateBitmapFromWicBitmap(&conv, None).ok()
        }
    }
    /// Turn a Windows icon (for example a file's icon from the shell) into a bitmap.
    pub fn icon_bitmap(&self, icon: HICON) -> Option<ID2D1Bitmap> {
        unsafe {
            let wb = self.wic.CreateBitmapFromHICON(icon).ok()?;
            let conv = self.wic.CreateFormatConverter().ok()?;
            conv.Initialize(&wb, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeMedianCut).ok()?;
            self.rt.CreateBitmapFromWicBitmap(&conv, None).ok()
        }
    }
    /// A bitmap from raw BGRA pixels (thumbnails made on another thread).
    pub fn bitmap_from_bgra(&self, w: u32, h: u32, px: &[u8]) -> Option<ID2D1Bitmap> {
        unsafe {
            let props = D2D1_BITMAP_PROPERTIES { pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED }, dpiX: 96.0, dpiY: 96.0 };
            self.rt.CreateBitmap(D2D_SIZE_U { width: w, height: h }, Some(px.as_ptr() as *const _), w * 4, &props).ok()
        }
    }
    /// Draw a bitmap covering `r` with rounded corners.
    pub fn bitmap(&self, bmp: &ID2D1Bitmap, r: R, rad: f32) {
        unsafe {
            let sz = bmp.GetSize();
            if sz.width <= 0.0 || sz.height <= 0.0 { return; }
            let k = (r.w / sz.width).max(r.h / sz.height);
            let ox = r.x + (r.w - sz.width * k) / 2.0;
            let oy = r.y + (r.h - sz.height * k) / 2.0;
            let props = D2D1_BITMAP_BRUSH_PROPERTIES { extendModeX: D2D1_EXTEND_MODE_CLAMP, extendModeY: D2D1_EXTEND_MODE_CLAMP, interpolationMode: D2D1_BITMAP_INTERPOLATION_MODE_LINEAR };
            if let Ok(b) = self.rt.CreateBitmapBrush(bmp, Some(&props), None) {
                b.SetTransform(&Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: ox, M32: oy });
                b.SetOpacity(self.alpha);
                self.rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r.d2(), radiusX: rad, radiusY: rad }, &b);
            }
        }
    }
}

impl Drop for Gfx {
    fn drop(&mut self) {
        unsafe {
            if !self.dib.is_invalid() { SelectObject(self.mem_dc, self.old); let _ = DeleteObject(self.dib); }
            let _ = DeleteDC(self.mem_dc);
        }
    }
}

