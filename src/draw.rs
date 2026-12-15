use std::ptr::{null, null_mut};
use windows_sys::{
    core::GUID,
    Win32::{
        Foundation::HWND,
        Graphics::{Gdi::*, GdiPlus::*},
    },
};
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
pub fn start() {
    unsafe {
        let mut t = 0;
        assert_eq!(
            GdiplusStartup(
                &mut t,
                &GdiplusStartupInput {
                    GdiplusVersion: 1,
                    ..Default::default()
                },
                null_mut()
            ),
            0
        );
    }
}
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub struct R {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}
pub type P = (i32, i32);
pub fn r(x: i32, y: i32, w: i32, h: i32) -> R {
    R { x, y, w, h }
}
pub fn bounds((x, y): P, (a, b): P) -> R {
    r(x.min(a), y.min(b), (x - a).abs(), (y - b).abs())
}
impl R {
    pub fn end(self) -> P {
        (self.x + self.w, self.y + self.h)
    }
    pub fn has(self, p: P) -> bool {
        p.0 >= self.x && p.1 >= self.y && p.0 < self.end().0 && p.1 < self.end().1
    }
    pub fn pad(self, t: i32) -> R {
        r(self.x + t, self.y + t, self.w - 2 * t, self.h - 2 * t)
    }
    pub fn offset(self, x: i32, y: i32) -> R {
        r(self.x + x, self.y + y, self.w, self.h)
    }
    pub fn inside(self, p: P) -> P {
        (
            p.0.clamp(self.x, self.end().0 - 1),
            p.1.clamp(self.y, self.end().1 - 1),
        )
    }
    pub fn intersect(self, b: R) -> R {
        let x = self.x.max(b.x);
        let y = self.y.max(b.y);
        r(
            x,
            y,
            (self.end().0.min(b.end().0) - x).max(0),
            (self.end().1.min(b.end().1) - y).max(0),
        )
    }
}
pub struct Grab {
    screen: HDC,
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    data: *mut u32,
    rect: R,
}
pub(crate) fn info(w: i32, h: i32) -> BITMAPINFO {
    BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: 40,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    }
}
impl Grab {
    pub fn new(rect: R) -> Option<Self> {
        unsafe {
            let screen = GetDC(null_mut());
            let dc = CreateCompatibleDC(screen);
            let mut data = null_mut();
            let bitmap =
                CreateDIBSection(screen, &info(rect.w, rect.h), 0, &mut data, null_mut(), 0);
            let old = SelectObject(dc, bitmap);
            let g = Self {
                screen,
                dc,
                bitmap,
                old,
                data: data.cast(),
                rect,
            };
            if old.is_null() || data.is_null() || screen.is_null() {
                None
            } else {
                Some(g)
            }
        }
    }
    pub fn read(&mut self, cursor: bool) -> Option<&mut [u32]> {
        unsafe {
            let R { x, y, w, h } = self.rect;
            if BitBlt(self.dc, 0, 0, w, h, self.screen, x, y, SRCCOPY | CAPTUREBLT) == 0 {
                return None;
            }
            if cursor {
                use windows_sys::Win32::UI::WindowsAndMessaging::*;
                let mut ci = CURSORINFO {
                    cbSize: std::mem::size_of::<CURSORINFO>() as u32,
                    ..Default::default()
                };
                if GetCursorInfo(&mut ci) != 0 && ci.flags == CURSOR_SHOWING {
                    let mut ic = ICONINFO::default();
                    if GetIconInfo(ci.hCursor, &mut ic) != 0 {
                        DrawIconEx(
                            self.dc,
                            ci.ptScreenPos.x - x - ic.xHotspot as i32,
                            ci.ptScreenPos.y - y - ic.yHotspot as i32,
                            ci.hCursor,
                            0,
                            0,
                            0,
                            null_mut(),
                            DI_NORMAL,
                        );
                        if !ic.hbmColor.is_null() {
                            DeleteObject(ic.hbmColor);
                        }
                        if !ic.hbmMask.is_null() {
                            DeleteObject(ic.hbmMask);
                        }
                    }
                }
            }
            GdiFlush();
            let s = std::slice::from_raw_parts_mut(self.data, (w * h) as usize);
            for c in s.iter_mut() {
                *c |= 0xff000000
            }
            Some(s)
        }
    }
}
impl Drop for Grab {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bitmap);
            DeleteDC(self.dc);
            ReleaseDC(null_mut(), self.screen);
        }
    }
}
#[derive(Clone)]
pub struct Image {
    pub w: i32,
    pub h: i32,
    pub pixels: Vec<u32>,
}
impl Image {
    pub fn new(w: i32, h: i32, color: u32) -> Self {
        assert!(w > 0 && h > 0);
        Self {
            w,
            h,
            pixels: vec![color; w as usize * h as usize],
        }
    }
    pub fn area(&self) -> R {
        r(0, 0, self.w, self.h)
    }
    pub fn crop(&self, rect: R) -> Self {
        let R { x, y, w, h } = self.area().intersect(rect);
        let mut out = Self::new(w, h, 0);
        for i in 0..h {
            let start = ((y + i) * self.w + x) as usize;
            out.pixels[(i * w) as usize..((i + 1) * w) as usize]
                .copy_from_slice(&self.pixels[start..start + w as usize])
        }
        out
    }
    pub fn get(&self, pt: P) -> u32 {
        let (x, y) = self.area().inside(pt);
        self.pixels[(y * self.w + x) as usize]
    }
    fn bmp(&self) -> Bitmap {
        unsafe {
            let mut b = null_mut();
            assert_eq!(
                GdipCreateBitmapFromScan0(
                    self.w,
                    self.h,
                    self.w * 4,
                    0x000e200b,
                    self.pixels.as_ptr().cast(),
                    &mut b
                ),
                0
            );
            Bitmap(b.cast())
        }
    }
    pub fn paint(&mut self) -> Canvas<'_> {
        unsafe {
            let b = self.bmp();
            let mut g = null_mut();
            GdipGetImageGraphicsContext(b.0, &mut g);
            GdipSetSmoothingMode(g, 4);
            GdipSetTextRenderingHint(g, 3);
            GdipSetPixelOffsetMode(g, 4);
            Canvas {
                g,
                _b: b,
                transform: std::cell::Cell::new((0, 0, 1.)),
                _marker: std::marker::PhantomData,
            }
        }
    }
    pub fn png(&self, path: &str) -> bool {
        unsafe {
            let b = self.bmp();
            GdipSaveImageToFile(
                b.0,
                wide(path).as_ptr(),
                &GUID::from_u128(0x557cf406_1a04_11d3_9a73_0000f81ef32e),
                null(),
            ) == 0
        }
    }
    pub fn encoded(&self) -> Option<Vec<u8>> {
        unsafe {
            use windows::{
                core::Interface,
                Win32::System::Com::StructuredStorage::{
                    CreateStreamOnHGlobal, GetHGlobalFromStream,
                },
            };
            use windows_sys::Win32::System::Memory::*;
            let st = CreateStreamOnHGlobal(Default::default(), true).ok()?;
            if GdipSaveImageToStream(
                self.bmp().0,
                st.as_raw(),
                &GUID::from_u128(0x557cf406_1a04_11d3_9a73_0000f81ef32e),
                null(),
            ) != 0
            {
                return None;
            }
            let mut info = windows::Win32::System::Com::STATSTG::default();
            st.Stat(&mut info, windows::Win32::System::Com::STATFLAG_NONAME)
                .ok()?;
            let mem = GetHGlobalFromStream(&st).ok()?.0;
            let len = usize::try_from(info.cbSize).ok()?;
            if len == 0 || len > GlobalSize(mem) {
                return None;
            }
            let ptr = GlobalLock(mem);
            if ptr.is_null() {
                return None;
            }
            let v = std::slice::from_raw_parts(ptr.cast(), len).to_vec();
            GlobalUnlock(mem);
            Some(v)
        }
    }
    pub fn blit(&self, window: HWND) {
        unsafe {
            if window.is_null() {
                return;
            }
            let dc = GetDC(window);
            if dc.is_null() {
                return;
            }
            SetDIBitsToDevice(
                dc,
                0,
                0,
                self.w as u32,
                self.h as u32,
                0,
                0,
                0,
                self.h as u32,
                self.pixels.as_ptr().cast(),
                &info(self.w, self.h),
                0,
            );
            ReleaseDC(window, dc);
        }
    }
}
struct Bitmap(*mut GpImage);
impl Drop for Bitmap {
    fn drop(&mut self) {
        unsafe {
            GdipDisposeImage(self.0);
        }
    }
}
struct Brush(*mut GpBrush);
fn brush(c: u32) -> Brush {
    unsafe {
        let mut b = null_mut();
        GdipCreateSolidFill(c, &mut b);
        Brush(b.cast())
    }
}
impl Drop for Brush {
    fn drop(&mut self) {
        unsafe {
            GdipDeleteBrush(self.0);
        }
    }
}
struct Pen(*mut GpPen);
fn pen(c: u32, t: f32) -> Pen {
    unsafe {
        let mut p = null_mut();
        GdipCreatePen1(c, t, 2, &mut p);
        GdipSetPenLineCap197819(p, 2, 2, 0);
        GdipSetPenLineJoin(p, 2);
        Pen(p)
    }
}
impl Drop for Pen {
    fn drop(&mut self) {
        unsafe {
            GdipDeletePen(self.0);
        }
    }
}
pub struct Canvas<'a> {
    g: *mut GpGraphics,
    _b: Bitmap,
    transform: std::cell::Cell<(i32, i32, f32)>,
    _marker: std::marker::PhantomData<&'a mut Image>,
}
impl Drop for Canvas<'_> {
    fn drop(&mut self) {
        unsafe {
            GdipDeleteGraphics(self.g);
        }
    }
}
fn points(p: &[P]) -> Vec<Point> {
    p.iter().map(|&(x, y)| Point { X: x, Y: y }).collect()
}
impl Canvas<'_> {
    pub fn transform(&self, x: i32, y: i32, k: f32) {
        unsafe {
            self.transform.set((x, y, k));
            GdipResetWorldTransform(self.g);
            GdipTranslateWorldTransform(self.g, x as f32, y as f32, 0);
            GdipScaleWorldTransform(self.g, k, k, 0);
        }
    }
    pub fn clip(&self, R { x, y, w, h }: R) {
        unsafe {
            GdipSetClipRectI(self.g, x, y, w, h, 0);
        }
    }
    pub fn unclip(&self) {
        unsafe {
            GdipResetClip(self.g);
        }
    }
    pub fn image(&self, img: &Image, R { x, y, w, h }: R) {
        unsafe {
            let b = img.bmp();
            GdipDrawImageRectI(self.g, b.0, x, y, w, h);
        }
    }
    pub fn draw_png(&self, data: &[u8], area: R) -> bool {
        use windows::{core::Interface, Win32::UI::Shell::SHCreateMemStream};
        unsafe {
            let Some(stream) = SHCreateMemStream(Some(data)) else {
                return false;
            };
            let mut image = null_mut();
            if GdipLoadImageFromStream(stream.as_raw(), &mut image) != 0 {
                return false;
            }
            // Drop the decoded image before releasing the backing stream.
            let bitmap = Bitmap(image);
            GdipSetInterpolationMode(self.g, InterpolationModeHighQualityBicubic);
            GdipDrawImageRectI(self.g, bitmap.0, area.x, area.y, area.w, area.h) == 0
        }
    }
    pub fn rect(&self, R { x, y, w, h }: R, c: u32) {
        unsafe {
            GdipFillRectangleI(self.g, brush(c).0, x, y, w, h);
        }
    }
    pub fn ellipse(&self, R { x, y, w, h }: R, c: u32, t: f32) {
        unsafe {
            if t <= 0. {
                GdipFillEllipseI(self.g, brush(c).0, x, y, w, h);
            } else {
                GdipDrawEllipseI(self.g, pen(c, t).0, x, y, w, h);
            }
        }
    }
    pub fn poly(&self, p: &[P], c: u32) {
        let q = points(p);
        unsafe {
            GdipFillPolygonI(self.g, brush(c).0, q.as_ptr(), q.len() as i32, 0);
        }
    }
    pub fn line(&self, p: &[P], c: u32, t: f32) {
        let q = points(p);
        unsafe {
            if p.len() == 1 {
                self.ellipse(
                    r(
                        p[0].0 - t as i32 / 2,
                        p[0].1 - t as i32 / 2,
                        t as i32,
                        t as i32,
                    ),
                    c,
                    0.,
                );
            } else {
                GdipDrawLinesI(self.g, pen(c, t).0, q.as_ptr(), q.len() as i32);
            }
        }
    }
    pub fn round(&self, a: R, d: i32, c: u32) {
        self.path(a, d, c, 0.)
    }
    pub fn clip_form(&self, area: R, round: i32, ellipse: bool, poly: &[P]) {
        self.geometry(area, round, 0, None, ellipse, poly)
    }
    pub fn path(&self, a: R, d: i32, c: u32, t: f32) {
        self.geometry(a, d, c, Some(t), false, &[])
    }
    fn geometry(
        &self,
        R { x, y, w, h }: R,
        d: i32,
        c: u32,
        t: Option<f32>,
        ellipse: bool,
        poly: &[P],
    ) {
        unsafe {
            if w <= 0 || h <= 0 {
                return;
            }
            let mut path = null_mut();
            GdipCreatePath(0, &mut path);
            let z = (2 * d).min(w).min(h);
            if ellipse {
                GdipAddPathEllipseI(path, x, y, w, h);
            } else if poly.len() >= 3 {
                let p = points(poly);
                GdipAddPathPolygonI(path, p.as_ptr(), p.len() as i32);
            } else if z <= 0 {
                GdipAddPathRectangleI(path, x, y, w, h);
            } else {
                for (a, b, ang) in [
                    (x, y, 180.),
                    (x + w - z, y, 270.),
                    (x + w - z, y + h - z, 0.),
                    (x, y + h - z, 90.),
                ] {
                    GdipAddPathArcI(path, a, b, z, z, ang, 90.);
                }
                GdipClosePathFigure(path);
            }
            match t {
                None => {
                    GdipSetClipPath(self.g, path, 0);
                }
                Some(t) if t > 0. => {
                    GdipDrawPath(self.g, pen(c, t).0, path);
                }
                _ => {
                    GdipFillPath(self.g, brush(c).0, path);
                }
            }
            GdipDeletePath(path);
        }
    }
    pub fn text(&self, a: R, s: &str, size: i32, c: u32) {
        self.label(a, s, size, c, 0, false, false)
    }
    pub fn mid(&self, a: R, s: &str, size: i32, c: u32) {
        self.label(a, s, size, c, 1, false, false)
    }
    pub fn curve(&self, p: [P; 4], c: u32, t: f32) {
        unsafe {
            GdipDrawBezierI(
                self.g,
                pen(c, t).0,
                p[0].0,
                p[0].1,
                p[1].0,
                p[1].1,
                p[2].0,
                p[2].1,
                p[3].0,
                p[3].1,
            );
        }
    }
    pub fn icon(&self, a: R, n: u32, size: i32, c: u32) {
        let (x, y, k) = self.transform.get();
        let pixels = ((size as f32 * k) / 2.).round().max(1.) as i32 * 2;
        let cx = x + ((a.x as f32 + a.w as f32 / 2.) * k).round() as i32;
        let cy = y + ((a.y as f32 + a.h as f32 / 2.) * k).round() as i32;
        self.transform(cx - pixels / 2, cy - pixels / 2, pixels as f32 / 24.);
        let drawn = crate::icons::draw(self, n, c);
        self.transform(x, y, k);
        if drawn {
            return;
        }
        self.label(
            a,
            &char::from_u32(n).unwrap_or_default().to_string(),
            size,
            c,
            1,
            true,
            false,
        )
    }
    #[allow(clippy::too_many_arguments)]
    pub fn label(&self, a: R, s: &str, size: i32, c: u32, align: i32, icon: bool, bold: bool) {
        if !icon {
            let (dx, dy, k) = self.transform.get();
            let scale = |v: i32| (v as f32 * k).round() as i32;
            let rect = r(
                dx + scale(a.x),
                dy + scale(a.y),
                scale(a.x + a.w) - scale(a.x),
                scale(a.y + a.h) - scale(a.y),
            );
            if let Some((img, area)) =
                crate::typeface::label(rect, s, size as f32 * k, c, align, bold)
            {
                self.transform(0, 0, 1.);
                // This is a coverage mask in device pixels. No filtering between
                // neighbouring texels or a second round of DPI scaling.
                unsafe {
                    let mut old = 0;
                    GdipGetInterpolationMode(self.g, &mut old);
                    GdipSetInterpolationMode(self.g, InterpolationModeNearestNeighbor);
                    self.image(&img, area);
                    GdipSetInterpolationMode(self.g, old);
                }
                self.transform(dx, dy, k);
                return;
            }
        }
        unsafe {
            let mut fam = null_mut();
            let mut font = null_mut();
            let mut fmt = null_mut();
            let name = if icon {
                "Segoe Fluent Icons"
            } else if s.chars().any(|c| matches!(c, '\u{0980}'..='\u{09ff}')) {
                "Nirmala UI"
            } else if s.chars().any(|c| matches!(c, '\u{0e00}'..='\u{0e7f}')) {
                "Leelawadee UI"
            } else if s.chars().any(|c| matches!(c, '\u{ac00}'..='\u{d7af}')) {
                "Malgun Gothic"
            } else if s
                .chars()
                .any(|c| matches!(c,'\u{3040}'..='\u{30ff}'|'\u{3400}'..='\u{9fff}'))
            {
                match s {
                    "日本語" => "Yu Gothic UI",
                    "繁體中文" => "Microsoft JhengHei UI",
                    "简体中文" => "Microsoft YaHei UI",
                    _ => match crate::i18n::strings().code {
                        "ja" => "Yu Gothic UI",
                        "zh-TW" => "Microsoft JhengHei UI",
                        _ => "Microsoft YaHei UI",
                    },
                }
            } else if bold {
                "Segoe UI Semibold"
            } else {
                "Segoe UI"
            };
            if GdipCreateFontFamilyFromName(wide(name).as_ptr(), null_mut(), &mut fam) != 0 {
                GdipCreateFontFamilyFromName(
                    wide(if icon {
                        "Segoe MDL2 Assets"
                    } else {
                        "Segoe UI"
                    })
                    .as_ptr(),
                    null_mut(),
                    &mut fam,
                );
            }
            if fam.is_null() {
                return;
            }
            GdipCreateFont(fam, size as f32, 0, 2, &mut font);
            GdipCreateStringFormat(4096, 0, &mut fmt);
            GdipSetStringFormatAlign(fmt, align);
            GdipSetStringFormatLineAlign(fmt, 1);
            GdipSetStringFormatTrimming(fmt, 3);
            let rect = RectF {
                X: a.x as f32,
                Y: a.y as f32,
                Width: a.w as f32,
                Height: a.h as f32,
            };
            GdipDrawString(self.g, wide(s).as_ptr(), -1, font, &rect, fmt, brush(c).0);
            GdipDeleteFont(font);
            GdipDeleteFontFamily(fam);
            GdipDeleteStringFormat(fmt);
        }
    }
}
