use crate::draw::*;
use std::time::{Duration, Instant};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    UI::{HiDpi::*, WindowsAndMessaging::*},
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Info,
    Shot,
    Movie,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Click {
    Close,
    Save,
    Folder,
}
pub struct Notice {
    pub kind: Kind,
    pub text: String,
    pub until: Instant,
    scale: f32,
    hot: Option<Click>,
}
impl Notice {
    pub fn new(kind: Kind, text: String) -> Self {
        let seconds = if kind == Kind::Info { 4 } else { 10 };
        Self {
            kind,
            text,
            until: Instant::now() + Duration::from_secs(seconds),
            scale: 1.,
            hot: None,
        }
    }
    fn height(&self) -> i32 {
        if self.kind == Kind::Info {
            60
        } else {
            94
        }
    }
    fn controls(&self) -> Vec<(Click, R, &'static str, u32)> {
        let mut controls = vec![(Click::Close, r(282, 7, 30, 30), "", 0xe711)];
        match self.kind {
            Kind::Shot => controls.push((Click::Save, r(12, 49, 296, 33), tr!(save), 0xe74e)),
            Kind::Movie => {
                controls.push((Click::Save, r(12, 49, 132, 33), tr!(save), 0xe74e));
                controls.push((Click::Folder, r(152, 49, 156, 33), tr!(folder), 0xe838));
            }
            Kind::Info => {}
        }
        controls
    }
    pub fn hit(&self, p: P) -> Option<Click> {
        let pt = (
            (p.0 as f32 / self.scale) as i32,
            (p.1 as f32 / self.scale) as i32,
        );
        self.controls()
            .into_iter()
            .find(|t| t.1.has(pt))
            .map(|t| t.0)
    }
    pub fn render(&self) -> Image {
        let k = self.scale;
        let mut out = Image::new(
            (320. * k).round() as i32,
            (self.height() as f32 * k).round() as i32,
            0xff24262c,
        );
        let c = out.paint();
        c.transform(0, 0, k);
        c.path(r(0, 0, 319, self.height() - 1), 10, 0xff484b53, 1.);
        let info = self.kind == Kind::Info;
        let len = self.text.chars().count();
        let y = if info && len <= 33 { 15 } else { 8 };
        crate::brand::draw(&c, r(12, y, 30, 30), k);
        if info && len <= 33 {
            c.label(r(53, 8, 224, 20), "Sniply", 12, 0xffc7cbd4, 0, false, true);
            c.text(
                r(53, 27, 254, 24),
                &self.text,
                if len > 30 { 12 } else { 14 },
                0xfff7f8fb,
            );
        } else if info {
            c.label(r(52, 10, 220, 26), "Sniply", 12, 0xffc7cbd4, 0, false, true);
            c.text(r(12, 37, 296, 21), &self.text, 12, 0xfff7f8fb);
        } else {
            c.label(
                r(53, 6, 230, 34),
                &self.text,
                if len > 29 { 12 } else { 14 },
                0xfff7f8fb,
                0,
                false,
                true,
            );
        }
        for (id, a, label, glyph) in self.controls() {
            let active = self.hot == Some(id);
            let primary = id == Click::Save;
            let col = if primary { 0xff35190a } else { 0xfff5f5f6 };
            if primary || id != Click::Close || active {
                c.round(
                    a,
                    6,
                    if primary {
                        if active {
                            0xffffa567
                        } else {
                            crate::ui::OR
                        }
                    } else if active {
                        0xff515157
                    } else {
                        0xff383a43
                    },
                );
            }
            if id == Click::Close {
                c.icon(a, glyph, 18, col)
            } else if self.kind == Kind::Shot {
                c.label(a, label, 14, col, 1, false, true);
            } else {
                c.icon(r(a.x + 8, a.y, 26, a.h), glyph, 18, col);
                c.label(
                    r(a.x + 36, a.y, a.w - 37, a.h),
                    label,
                    13,
                    col,
                    0,
                    false,
                    true,
                );
            }
        }
        drop(c);
        out
    }
    pub unsafe fn show(&mut self, hwnd: HWND) {
        if hwnd.is_null() {
            return;
        }
        let mut p = POINT::default();
        GetCursorPos(&mut p);
        let monitor = MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO {
            cbSize: std::mem::size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        if GetMonitorInfoW(monitor, &mut mi) == 0 {
            return;
        }
        let (mut dx, mut dy) = (96, 96);
        GetDpiForMonitor(monitor, 0, &mut dx, &mut dy);
        self.scale = (dx as f32 / 96.).clamp(1., 4.);
        let img = self.render();
        let margin = (18. * self.scale) as i32;
        SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            mi.rcWork.right - img.w - margin,
            mi.rcWork.bottom - img.h - margin,
            img.w,
            img.h,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
        img.blit(hwnd);
    }
    pub unsafe fn hover(&mut self, hwnd: HWND, pt: P) {
        let hot = self.hit(pt);
        if hot != self.hot {
            self.hot = hot;
            self.render().blit(hwnd)
        }
        SetCursor(LoadCursorW(
            std::ptr::null_mut(),
            if hot.is_some() { IDC_HAND } else { IDC_ARROW },
        ));
    }
}
