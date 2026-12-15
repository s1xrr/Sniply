//! Each pin owns the flattened capture. Zoom and alpha affect display only.
use crate::draw::*;
use std::ptr::null_mut;
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Dwm::*, Gdi::*},
    System::LibraryLoader::GetModuleHandleW,
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

#[derive(Debug, PartialEq, Eq)]
pub enum Command {
    None,
    Copy,
    Save,
    Close,
}
fn shortcut(key: usize, ctrl: bool, repeated: bool) -> Command {
    match (key, ctrl, repeated) {
        (27, _, false) => Command::Close,
        (67, true, false) => Command::Copy,
        (83, true, false) => Command::Save,
        _ => Command::None,
    }
}

#[derive(Clone, Copy)]
struct View {
    area: R,
    zoom: i32,
    opacity: i32,
}
impl View {
    fn scroll(self, original: R, at: P, steps: i32, ctrl: bool) -> Self {
        if ctrl {
            return Self {
                opacity: (self.opacity + steps * 10).clamp(10, 100),
                ..self
            };
        }
        let zoom = (self.zoom + steps).clamp(-12, 12);
        let factor = 1.2_f64.powi(zoom);
        let w = (original.w as f64 * factor).round() as i32;
        let h = (original.h as f64 * factor).round() as i32;
        // Limit enlarged intermediate surfaces. Small regions can still return to 1:1.
        if (zoom < 0 && (w < 12 || h < 12))
            || (zoom > 0 && (i64::from(w) * i64::from(h) > 16_777_216 || w > 16384 || h > 16384))
        {
            return self;
        }
        let anchor = |mouse: i32, origin: i32, old: i32, new: i32| {
            mouse - ((mouse - origin) as f64 * new as f64 / old as f64).round() as i32
        };
        Self {
            area: r(
                anchor(at.0, self.area.x, self.area.w, w),
                anchor(at.1, self.area.y, self.area.h, h),
                w,
                h,
            ),
            zoom,
            ..self
        }
    }
}

pub struct Pin {
    pub hwnd: HWND,
    pub image: Image,
    view: View,
    drag: Option<P>,
    wheel: i32,
    ctrl: bool,
}

impl Pin {
    pub unsafe fn create(image: Image, area: R) -> Option<Self> {
        if area.w != image.w
            || area.h != image.h
            || !image.pixels.iter().any(|pixel| pixel >> 24 > 0)
        {
            return None;
        }
        let class = wide("Sniply.PinnedImage");
        let module = GetModuleHandleW(null_mut());
        let wc = WNDCLASSW {
            style: CS_DBLCLKS,
            lpfnWndProc: Some(crate::os::proc),
            hInstance: module,
            lpszClassName: class.as_ptr(),
            hCursor: LoadCursorW(null_mut(), IDC_SIZEALL),
            ..Default::default()
        };
        if RegisterClassW(&wc) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
            return None;
        }
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST,
            class.as_ptr(),
            wide("Sniply").as_ptr(),
            WS_POPUP,
            area.x,
            area.y,
            area.w,
            area.h,
            null_mut(),
            null_mut(),
            module,
            null_mut(),
        );
        if hwnd.is_null() {
            return None;
        }
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE as u32,
            (&DWMWCP_DONOTROUND as *const i32).cast(),
            4,
        );
        let pin = Self {
            hwnd,
            image,
            view: View {
                area,
                zoom: 0,
                opacity: 100,
            },
            drag: None,
            wheel: 0,
            ctrl: false,
        };
        pin.paint(pin.view).then_some(pin)
    }
    pub unsafe fn show(&self) {
        #[cfg(not(test))]
        {
            ShowWindow(self.hwnd, SW_SHOW);
            SetForegroundWindow(self.hwnd);
        }
    }

    unsafe fn paint(&self, view: View) -> bool {
        let R { x, y, w, h } = view.area;
        let resized;
        let src = if view.zoom == 0 {
            &self.image
        } else {
            resized = self.scaled(w, h);
            &resized
        };
        if src.pixels.len() != w as usize * h as usize {
            return false;
        }
        let dc = CreateCompatibleDC(null_mut());
        if dc.is_null() {
            return false;
        }
        let mut pixels = null_mut();
        let bitmap = CreateDIBSection(dc, &info(w, h), DIB_RGB_COLORS, &mut pixels, null_mut(), 0);
        let mut ok = false;
        if !bitmap.is_null() && !pixels.is_null() {
            let old = SelectObject(dc, bitmap);
            if !old.is_null() {
                std::ptr::copy_nonoverlapping(src.pixels.as_ptr(), pixels.cast(), src.pixels.len());
                let blend = BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8,
                    BlendFlags: 0,
                    SourceConstantAlpha: ((view.opacity * 255 + 50) / 100) as u8,
                    AlphaFormat: AC_SRC_ALPHA as u8,
                };
                ok = UpdateLayeredWindow(
                    self.hwnd,
                    null_mut(),
                    &POINT { x, y },
                    &SIZE { cx: w, cy: h },
                    dc,
                    &POINT::default(),
                    0,
                    &blend,
                    ULW_ALPHA,
                ) != 0;
                SelectObject(dc, old);
            }
        }
        if !bitmap.is_null() {
            DeleteObject(bitmap);
        }
        DeleteDC(dc);
        ok
    }
    fn scaled(&self, w: i32, h: i32) -> Image {
        let mut result = Image::new(w, h, 0);
        result.paint().image(&self.image, r(0, 0, w, h));
        result
    }
    fn stop_drag(&mut self) {
        self.drag = None;
        unsafe {
            if GetCapture() == self.hwnd {
                ReleaseCapture();
            }
        }
    }
    unsafe fn move_to(&mut self, x: i32, y: i32) {
        if SetWindowPos(
            self.hwnd,
            null_mut(),
            x,
            y,
            0,
            0,
            SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
        ) != 0
        {
            self.view.area.x = x;
            self.view.area.y = y;
        }
    }
    pub unsafe fn event(&mut self, msg: u32, w: usize, l: isize) -> Command {
        let at = (l as i16 as i32, (l >> 16) as i16 as i32);
        match msg {
            WM_CLOSE | WM_LBUTTONDBLCLK => return Command::Close,
            WM_KEYDOWN => {
                let cmd = shortcut(w, GetKeyState(VK_CONTROL as i32) < 0, l & (1 << 30) != 0);
                if cmd != Command::None {
                    self.stop_drag();
                }
                return cmd;
            }
            WM_LBUTTONDOWN => {
                SetFocus(self.hwnd);
                SetCapture(self.hwnd);
                self.drag = Some(at);
            }
            WM_MOUSEMOVE if self.drag.is_some() => {
                if w & 1 == 0 || GetCapture() != self.hwnd {
                    self.stop_drag();
                } else if let Some((u, v)) = self.drag {
                    let mut p = POINT::default();
                    if GetCursorPos(&mut p) != 0 {
                        self.move_to(p.x - u, p.y - v);
                    }
                }
            }
            WM_LBUTTONUP | WM_CAPTURECHANGED | WM_CANCELMODE | WM_KILLFOCUS => self.stop_drag(),
            WM_MOUSEWHEEL if self.drag.is_none() => {
                let ctrl = w & 8 != 0;
                if self.ctrl != ctrl {
                    self.wheel = 0;
                    self.ctrl = ctrl;
                }
                self.wheel += (w >> 16) as i16 as i32;
                let steps = self.wheel / 120;
                self.wheel %= 120;
                if steps != 0 {
                    let next = self.view.scroll(self.image.area(), at, steps, ctrl);
                    if self.paint(next) {
                        self.view = next;
                    }
                }
            }
            _ => {}
        }
        Command::None
    }
}

impl Drop for Pin {
    fn drop(&mut self) {
        self.stop_drag();
        unsafe {
            DestroyWindow(self.hwnd);
        }
    }
}

#[test]
fn independent_hidden_pins() {
    crate::draw::start();
    assert_eq!(shortcut(67, true, false), Command::Copy);
    assert_eq!(shortcut(83, true, false), Command::Save);
    assert_eq!(shortcut(83, false, false), Command::None);
    assert_eq!(shortcut(27, false, true), Command::None);
    unsafe {
        let make = |color| Pin::create(Image::new(200, 100, color), r(100, 100, 200, 100)).unwrap();
        let mut a = make(0xffcc9955);
        let mut b = make(0xff239885);
        let hwnd = a.hwnd;
        assert_eq!(IsWindowVisible(hwnd), 0);
        assert_ne!(GetWindowLongW(hwnd, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST, 0);
        assert_ne!(GetClassLongW(hwnd, GCL_STYLE) & CS_DBLCLKS, 0);
        a.move_to(-110, 50);
        let at = 100 << 16;
        a.event(WM_MOUSEWHEEL, 60 << 16, at);
        a.event(WM_MOUSEWHEEL, 60 << 16, at);
        a.event(WM_MOUSEWHEEL, ((-120i16) as u16 as usize) << 16 | 8, at);
        assert_eq!(a.view.area, r(-132, 40, 240, 120));
        assert_eq!(a.view.opacity, 90);
        assert_eq!(a.image.area(), r(0, 0, 200, 100));
        assert_eq!(a.image.get((100, 50)), 0xffcc9955);
        assert_eq!(b.view.opacity, 100);
        assert_eq!(b.view.area, r(100, 100, 200, 100));
        assert_eq!(a.event(WM_LBUTTONDBLCLK, 0, 0), Command::Close);
        drop(a);
        assert_eq!(IsWindow(hwnd), 0);
        assert_ne!(IsWindow(b.hwnd), 0);
        assert_eq!(b.event(WM_KEYDOWN, 27, 0), Command::Close);
    }
}
#[test]
fn zoom_at_cursor_and_opacity_limits() {
    let source = r(0, 0, 400, 300);
    let initial = View {
        area: r(-800, -300, 400, 300),
        zoom: 0,
        opacity: 100,
    };
    let enlarged = initial.scroll(source, (-600, -150), 1, false);
    assert_eq!(enlarged.area, r(-840, -330, 480, 360));
    let faint = enlarged.scroll(source, (0, 0), -20, true);
    assert_eq!(faint.area, enlarged.area);
    assert_eq!(faint.opacity, 10);
    assert_eq!(faint.scroll(source, (0, 0), 20, true).opacity, 100);
    assert_eq!(
        faint.scroll(source, (-600, -150), -1, false).area,
        initial.area
    );
}
