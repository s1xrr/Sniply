use crate::{draw::*, edit::*, model::*};
use std::time::Instant;
use Action::*;
const BG: u32 = 0xff17191d;
const PANEL: u32 = 0xff24262c;
const LINE: u32 = 0xff474a51;
const TXT: u32 = 0xfff7f8fb;
const MUT: u32 = 0xffc7cbd4;
pub const OR: u32 = 0xffff9147;
const DARK: u32 = 0xff2b160a;
fn surface(c: &Canvas, b: R) {
    for n in [6, 3, 1] {
        c.round(b.pad(-n).offset(0, 3), 12 + n, 0x16000000)
    }
    c.round(b, 15, PANEL);
    c.path(b, 15, 0xff53565f, 1.)
}
struct Ui<'a, 'b> {
    m: &'a mut Model,
    c: &'a Canvas<'b>,
    w: i32,
    h: i32,
}
impl Ui<'_, '_> {
    // Round edges inward independently. A scaled display origin need not
    // fall on an integral logical pixel, particularly on mixed-DPI desktops.
    fn control_bounds(&self) -> R {
        let Some(cap) = &self.m.cap else {
            return r(0, 0, self.w, self.h);
        };
        let a = cap.monitor;
        let x = (a.x as f32 / self.m.scale).ceil() as i32;
        let y = (a.y as f32 / self.m.scale).ceil() as i32;
        let (right, bottom) = self.m.logical(a.end());
        r(x, y, right - x, bottom - y)
    }
    fn hit(&mut self, a: R, cmd: Action, tip: &'static str) {
        self.m.buttons.push((a, cmd, tip))
    }
    fn button(&mut self, a: R, cmd: Action, icon: u32, label: &str, tip: &'static str, state: i32) {
        self.hit(a, cmd, tip);
        let hot = a.has(self.m.logical(self.m.cursor));
        let c = self.c;
        let color = match state {
            1 => OR,
            2 => DARK,
            3 => 0xffffffff,
            4 => MUT,
            _ => TXT,
        };
        let fill = match state {
            1 => {
                if hot {
                    0xff68422f
                } else {
                    0xff50372d
                }
            }
            2 => {
                if hot {
                    0xffffa567
                } else {
                    OR
                }
            }
            3 => {
                if hot {
                    0xffe05541
                } else {
                    0xffc63529
                }
            }
            4 => {
                if hot {
                    0xff505057
                } else {
                    0xff3d3d42
                }
            }
            _ if hot => 0xff45454a,
            _ => 0,
        };
        if fill != 0 {
            c.round(a, 9, fill)
        }
        let has = !label.is_empty();
        if icon != 0 {
            let glyph_size = if has {
                20
            } else if a.w < 32 {
                16
            } else if a.h >= 40 {
                24
            } else {
                22
            };
            c.icon(
                if has { r(a.x + 6, a.y, 28, a.h) } else { a },
                icon,
                glyph_size,
                color,
            )
        }
        if has {
            if icon == 0 {
                c.mid(a, label, 14, color)
            } else {
                c.label(
                    r(a.x + 35, a.y, a.w - 37, a.h),
                    label,
                    14,
                    color,
                    0,
                    false,
                    true,
                )
            }
        }
    }
    fn btn(&mut self, x: i32, y: i32, cmd: Action, ic: u32, tip: &'static str, selected: bool) {
        self.button(r(x, y, 36, 36), cmd, ic, "", tip, selected as i32)
    }
    fn sep(&self, x: i32, y: i32) {
        self.c.rect(r(x, y + 7, 1, 22), LINE)
    }
    fn capture_bar(&mut self, x: i32, y: i32) {
        use crate::model::Menu as M;
        let bar = r(x - 173, y, 346, 50);
        surface(self.c, bar);
        self.hit(bar, Nothing, "");
        let tile = |dx| r(bar.x + dx, y + 8, 34, 34);
        let selected = |on| if on { 2 } else { 0 };
        for (i, &(mode, ic, name)) in modes().iter().enumerate() {
            self.button(
                tile([8, 46, 180, 218][i]),
                Start(mode),
                ic,
                "",
                name,
                selected(self.m.mode == mode),
            );
        }
        for d in [87, 173, 259] {
            self.c.rect(r(bar.x + d, y + 14, 1, 22), LINE);
        }
        let (_, name, g) = shapes().into_iter().find(|t| t.0 == self.m.shape).unwrap();
        self.button(
            tile(132),
            Menu(M::Shapes),
            g,
            "",
            name,
            selected(self.m.menu == M::Shapes),
        );
        self.button(
            tile(94),
            EditMode,
            0xed63,
            "",
            if self.m.prefs.editing {
                tr!(edit_off)
            } else {
                tr!(edit_on)
            },
            selected(self.m.prefs.editing),
        );
        self.button(
            tile(266),
            Menu(M::Settings),
            0xe713,
            "",
            tr!(settings),
            selected(matches!(
                self.m.menu,
                M::Settings | M::Hotkeys | M::Languages
            )),
        );
        self.button(tile(304), Cancel, 0xe711, "", tr!(cancel_esc), 0);
    }
    fn tools(&mut self, x: i32, y: i32) {
        for (i, &(t, ic, s)) in tools().iter().enumerate() {
            self.btn(x + i as i32 * 38, y, Tool(t), ic, s, self.m.tool == t)
        }
        self.sep(x + 304, y);
        self.btn(
            x + 314,
            y,
            Menu(crate::model::Menu::Palette),
            0,
            tr!(style),
            matches!(
                self.m.menu,
                crate::model::Menu::Palette | crate::model::Menu::Custom
            ),
        );
        let (_, color, _) = self.m.style();
        self.c
            .ellipse(r(x + 321, y + 7, 22, 22), color | 0xff000000, 0.);
        self.c.ellipse(r(x + 321, y + 7, 22, 22), 0x99ffffff, 1.);
        self.sep(x + 356, y);
        self.btn(x + 362, y, Undo, 0xe7a7, tr!(undo), false);
        self.btn(x + 400, y, Redo, 0xe7a6, tr!(redo), false)
    }
    fn selection(&mut self) {
        let c = self.c;
        let bounds = self.control_bounds();
        let (right, bottom) = bounds.end();
        let x = bounds.x + bounds.w / 2;
        let y = bounds.y + 16;
        let ready = self.m.cap.as_ref().unwrap().region.is_some();
        if !ready {
            if self.m.cap.as_ref().unwrap().drag.is_empty() {
                self.capture_bar(x, y);
                let s = match self.m.mode {
                    Mode::Pick => tr!(pick_hint),
                    Mode::Ocr => tr!(ocr_hint),
                    Mode::Video => tr!(video_hint),
                    _ => match self.m.shape {
                        Shape::Window => tr!(window_hint),
                        Shape::Monitor | Shape::Last | Shape::All => tr!(click_capture),
                        _ if self.m.prefs.editing => tr!(edit_hint),
                        _ => tr!(copy_hint),
                    },
                };
                if self.m.menu == crate::model::Menu::Closed {
                    let tip = if self
                        .m
                        .hovered
                        .is_some_and(|t| t.elapsed().as_millis() > 420)
                    {
                        self.m.hit().map(|t| t.2).filter(|s| !s.is_empty())
                    } else {
                        None
                    };
                    let label = tip.unwrap_or(s);
                    let width = (label.chars().count() as i32 * 7 + 34).clamp(112, 374);
                    let hint = r(x - width / 2, y + 58, width, 28);
                    c.round(hint, 10, 0xff191b20);
                    c.path(hint, 10, 0xff414349, 1.);
                    c.mid(hint, label, 12, TXT);
                }
            }
            if self.m.mode == Mode::Pick && self.m.menu == crate::model::Menu::Closed {
                let (u, v) = self.m.logical(self.m.cursor);
                let left = if u + 175 <= right { u + 21 } else { u - 161 };
                let top = if v + 194 <= bottom { v + 24 } else { v - 182 };
                let a = r(
                    left.clamp(bounds.x + 10, right - 150),
                    top.clamp(bounds.y + 10, bottom - 168),
                    140,
                    158,
                );
                surface(c, a);
                let im = &self.m.cap.as_ref().unwrap().screen;
                for j in 0..11 {
                    for i in 0..11 {
                        let col = im.get((self.m.cursor.0 + i - 5, self.m.cursor.1 + j - 5));
                        c.rect(r(a.x + 10 + i * 11, a.y + 9 + j * 11, 11, 11), col)
                    }
                }
                c.path(r(a.x + 64, a.y + 63, 13, 13), 1, 0xff000000, 3.);
                c.path(r(a.x + 64, a.y + 63, 13, 13), 1, TXT, 1.);
                c.mid(
                    r(a.x, a.y + 129, a.w, 26),
                    &format!("#{:06X}", im.get(self.m.cursor) & 0xffffff),
                    15,
                    TXT,
                );
            }
        }
        let cap = self.m.cap.as_ref().unwrap();
        if let Some(s) = cap
            .region
            .as_ref()
            .or(self.m.candidate(self.m.cursor).as_ref())
        {
            let a = s.area;
            let (u, v) = self.m.logical((a.x, a.y));
            let (end, b) = self.m.logical(a.end());
            let h = if v >= bounds.y + 44 {
                v - 36
            } else if b + 42 <= bottom {
                b + 5
            } else {
                bounds.y + 10
            };
            let badge = r(
                u.clamp(bounds.x + 8, right - 168),
                h.clamp(bounds.y + 8, bottom - 37),
                160,
                29,
            );
            let more = if s.shape == Shape::Round {
                format!("   R {}", s.radius)
            } else {
                String::new()
            };
            c.round(badge, 6, 0xe9232327);
            c.mid(badge, &format!("{} × {}{}", a.w, a.h, more), 13, TXT);
            if ready {
                let yy = if b + 80 <= bottom {
                    b + 14
                } else if v >= bounds.y + 110 {
                    v - 100
                } else {
                    bottom - 66
                }
                .clamp(bounds.y + 10, bottom - 66);
                let center = (u.max(bounds.x) + end.min(right)) / 2;
                if self.m.mode == Mode::Video {
                    let l = center.clamp(bounds.x + 218, right - 218) - 158;
                    let panel = r(l - 48, yy, 410, 54);
                    surface(c, panel);
                    self.hit(panel, Nothing, "");
                    self.btn(l - 40, yy + 9, Switch, 0xe722, tr!(to_photo), false);
                    self.sep(l + 1, yy + 9);
                    self.btn(
                        l + 10,
                        yy + 9,
                        Mic,
                        if self.m.prefs.audio.mic {
                            0xe720
                        } else {
                            0xec54
                        },
                        tr!(mic),
                        self.m.prefs.audio.mic,
                    );
                    self.btn(
                        l + 52,
                        yy + 9,
                        Sound,
                        if self.m.prefs.audio.system {
                            0xe767
                        } else {
                            0xe74f
                        },
                        tr!(audio),
                        self.m.prefs.audio.system,
                    );
                    let a = r(l + 92, yy + 9, 76, 36);
                    let active = self.m.menu == crate::model::Menu::FrameRates;
                    self.button(
                        a,
                        Menu(crate::model::Menu::FrameRates),
                        0,
                        "",
                        tr!(fps),
                        if active { 1 } else { 4 },
                    );
                    let ink = if active { OR } else { TXT };
                    c.mid(
                        r(a.x + 2, a.y, 55, 36),
                        &format!("{} FPS", self.m.prefs.fps),
                        13,
                        ink,
                    );
                    c.icon(r(a.x + 55, a.y, 16, 36), 0xe70d, 12, ink);
                    self.button(
                        r(l + 173, yy + 9, 132, 36),
                        Record,
                        0xe7c8,
                        tr!(record),
                        tr!(start_record),
                        3,
                    );
                    self.btn(l + 316, yy + 9, Cancel, 0xe711, tr!(cancel), false);
                } else {
                    let l = center.clamp(bounds.x + 350, right - 350) - 291;
                    let panel = r(l - 48, yy, 678, 56);
                    surface(c, panel);
                    self.hit(panel, Nothing, "");
                    self.btn(l - 40, yy + 10, Switch, 0xe714, tr!(to_video), false);
                    self.sep(l, yy + 10);
                    self.tools(l + 8, yy + 10);
                    self.sep(l + 456, yy + 10);
                    self.button(r(l + 464, yy + 10, 36, 36), Pin, 0xe718, "", tr!(pin), 4);
                    self.btn(l + 503, yy + 10, Save, 0xe74e, tr!(save), false);
                    self.button(
                        r(l + 543, yy + 10, 36, 36),
                        Copy,
                        0xe8c8,
                        "",
                        tr!(copy_enter),
                        2,
                    );
                    self.btn(l + 585, yy + 10, Cancel, 0xe711, tr!(close), false)
                }
            }
        }
    }

    fn slider(&mut self, bar: R, kind: crate::model::Slider, f: f32, color: u32) {
        use crate::model::Slider as S;
        let c = self.c;
        let x = bar.x;
        let y = bar.y + bar.h / 2;
        let w = bar.w;
        let xx = x + ((w - 1) as f32 * f.clamp(0., 1.)).round() as i32;
        self.hit(bar, Slider(kind), "");
        if kind == S::Width {
            c.round(r(x, y - 2, w, 4), 2, 0xff777b83);
            if xx > x {
                c.round(r(x, y - 2, (xx - x).max(4), 4), 2, OR);
            }
        } else {
            // Precompose the checkerboard and gradient in one small bitmap.
            let mut strip = Image::new(w, 12, 0);
            for j in 0..12 {
                for i in 0..w {
                    let amount = (i * 255 / (w - 1)) as u32;
                    let check = if (i / 6 + j / 6) % 2 == 0 { 216 } else { 148 };
                    let mix = |s: u32| {
                        ((((color >> s) & 255) * (255 - amount) + check * amount) / 255) << s
                    };
                    strip.pixels[(j * w + i) as usize] = match kind {
                        S::Channel(s) => (color & !(255 << s)) | (amount << s),
                        _ => 0xff000000 | mix(16) | mix(8) | mix(0),
                    };
                }
            }
            c.image(&strip, r(x, y - 6, w, 12));
        }
        c.ellipse(r(xx - 10, y - 10, 20, 20), 0xff17191d, 0.);
        c.ellipse(r(xx - 9, y - 9, 18, 18), 0xff656970, 1.);
        c.ellipse(r(xx - 6, y - 6, 12, 12), OR, 0.);
    }
    fn palette(&mut self, x: i32, y: i32) {
        use crate::model::Slider as S;
        let c = self.c;
        let (tool, color, size) = self.m.style();
        c.label(
            r(x + 18, y + 6, 130, 34),
            tr!(colors),
            16,
            TXT,
            0,
            false,
            true,
        );
        self.button(
            r(x + 150, y + 7, 124, 32),
            Custom,
            0xe710,
            tr!(custom_color),
            tr!(rgb_hint),
            0,
        );
        let cursor = self.m.logical(self.m.cursor);
        for (i, &col) in COLORS.iter().enumerate() {
            let u = x + 34 + 44 * (i as i32 % 6);
            let v = y + 63 + 38 * (i as i32 / 6);
            let tile = r(u - 19, v - 18, 38, 36);
            self.hit(tile, Color(col), "");
            let on = col == (color | 0xff000000);
            c.ellipse(r(u - 15, v - 15, 30, 30), col, 0.);
            c.ellipse(r(u - 15, v - 15, 30, 30), 0x55ffffff, 1.);
            if on || tile.has(cursor) {
                c.ellipse(r(u - 18, v - 18, 36, 36), if on { OR } else { MUT }, 2.);
            }
            if on {
                let light =
                    ((col >> 16 & 255) * 299 + (col >> 8 & 255) * 587 + (col & 255) * 114) > 146000;
                c.icon(
                    r(u - 10, v - 10, 20, 20),
                    0xe73e,
                    17,
                    if light { BG } else { TXT },
                );
            }
        }
        let alpha = 1. - (color >> 24) as f32 / 255.;
        c.label(
            r(x + 18, y + 239, 160, 29),
            tr!(opacity),
            14,
            TXT,
            0,
            false,
            true,
        );
        c.label(
            r(x + 194, y + 239, 76, 29),
            &format!("{:.0}%", alpha * 100.),
            13,
            MUT,
            2,
            false,
            false,
        );
        self.slider(r(x + 22, y + 267, 244, 28), S::Opacity, alpha, color);
        if tool == crate::edit::Tool::Cover {
            c.round(r(x + 18, y + 313, 252, 42), 8, color);
            c.mid(r(x + 8, y + 361, 272, 28), tr!(fill_hint), 13, MUT);
        } else {
            c.label(
                r(x + 18, y + 301, 145, 30),
                tr!(size),
                14,
                TXT,
                0,
                false,
                true,
            );
            c.label(
                r(x + 155, y + 301, 115, 30),
                &format!(
                    "{} px",
                    if tool == crate::edit::Tool::Text {
                        15 + 5 * size
                    } else {
                        size
                    }
                ),
                13,
                MUT,
                2,
                false,
                false,
            );
            let pts: Vec<_> = (0..=96)
                .map(|i| {
                    (
                        x + 36 + 216 * i / 96,
                        y + 347 - ((i as f32 * std::f32::consts::TAU / 96.).sin() * 7.) as i32,
                    )
                })
                .collect();
            let preview = if size <= 12 {
                size as f32
            } else {
                12. + (size - 12) as f32 * 11. / (tool.max_size() - 12) as f32
            };
            c.line(&pts, color, preview);
            self.slider(
                r(x + 22, y + 363, 244, 32),
                S::Width,
                (size - 1) as f32 / (tool.max_size() - 1) as f32,
                color,
            );
        }
    }
    fn custom_color(&mut self, x: i32, y: i32) {
        let c = self.c;
        self.btn(x + 7, y + 6, Custom, 0xe76b, tr!(back), false);
        c.label(
            r(x + 50, y + 6, 200, 36),
            tr!(custom_color),
            16,
            TXT,
            0,
            false,
            true,
        );
        let rgb = self.m.custom;
        c.round(r(x + 18, y + 51, 252, 54), 9, rgb);
        for (i, (s, label)) in [(16, tr!(red)), (8, tr!(green)), (0, tr!(blue))]
            .into_iter()
            .enumerate()
        {
            let yy = y + 112 + i as i32 * 59;
            let value = (rgb >> s) & 255u32;
            c.text(r(x + 18, yy, 150, 26), label, 14, TXT);
            c.label(
                r(x + 198, yy, 72, 26),
                &value.to_string(),
                13,
                MUT,
                2,
                false,
                false,
            );
            self.slider(
                r(x + 22, yy + 24, 244, 28),
                crate::model::Slider::Channel(s),
                value as f32 / 255.,
                rgb,
            );
        }
        c.round(r(x + 18, y + 294, 252, 38), 7, BG);
        c.text(r(x + 30, y + 295, 66, 36), "HEX", 13, MUT);
        let code = if self.m.hex.is_empty() {
            format!("#{:06X}", rgb & 0xffffff)
        } else {
            format!("#{}", self.m.hex)
        };
        c.label(r(x + 94, y + 295, 161, 36), &code, 15, TXT, 2, false, true);
        self.button(
            r(x + 18, y + 348, 252, 38),
            ConfirmColor,
            0,
            tr!(apply),
            tr!(hex_hint),
            2,
        );
    }
    fn frame_rates(&mut self, x: i32, y: i32) {
        for (i, fps) in crate::keys::FRAME_RATES.into_iter().enumerate() {
            self.button(
                r(x + i as i32 * 48, y, 44, 28),
                Fps(fps),
                0,
                &fps.to_string(),
                tr!(fps),
                if self.m.prefs.fps == fps { 1 } else { 4 },
            );
        }
    }
    fn popup(&mut self) {
        use crate::model::Menu as M;
        let c = self.c;
        let (x, y) = self.m.menu_at;
        let defaults_height = if self.m.capture_handler.is_some() {
            32
        } else {
            0
        };
        let (w, h) = match self.m.menu {
            M::Closed => return,
            M::Palette | M::Custom => (288, 402),
            M::Shapes => (288, 434),
            M::FrameRates => (204, 44),
            M::Settings => (398, 429 + defaults_height),
            M::Languages => (
                444,
                86 + crate::i18n::LANGUAGES.len().div_ceil(2) as i32 * 31,
            ),
            M::Hotkeys => (428, 284 + if self.m.system_photo { 50 } else { 0 }),
        };
        let x = if self.m.menu == M::FrameRates {
            x + 38 - w / 2
        } else if matches!(self.m.menu, M::Palette | M::Custom) {
            x + 18 - w / 2
        } else if matches!(self.m.menu, M::Settings | M::Hotkeys | M::Languages) {
            x + 36 - w
        } else {
            x
        };
        let bounds = self.control_bounds();
        let on_bar = self.m.cap.as_ref().is_some_and(|c| c.region.is_none())
            && matches!(
                self.m.menu,
                M::Shapes | M::Settings | M::Hotkeys | M::Languages
            );
        let y = if on_bar { y + 9 } else { y };
        let x = if on_bar {
            bounds.x + (bounds.w - w) / 2
        } else {
            x
        };
        let x = x.min(bounds.end().0 - w - 9).max(bounds.x + 9);
        let gap = if self.m.cap.is_some() && !on_bar {
            9
        } else {
            0
        };
        let below = y + gap;
        let above = y - 54 - gap - h;
        let y = if !on_bar
            && below + h + 10 > bounds.end().1
            && (above >= bounds.y + 8 || y - 54 - bounds.y > bounds.end().1 - y)
        {
            above
        } else {
            below
        };
        let y = y.min(bounds.end().1 - h - 10).max(bounds.y + 8);
        let b = r(x, y, w, h);
        surface(c, b);
        self.hit(b, Nothing, "");
        match self.m.menu {
            M::FrameRates => self.frame_rates(x + 8, y + 8),
            M::Shapes => {
                c.label(
                    r(x + 18, y + 6, 260, 36),
                    tr!(shape),
                    16,
                    TXT,
                    0,
                    false,
                    true,
                );
                for (i, &(s, txt, ic)) in shapes().iter().enumerate() {
                    let yy = y + 46 + i as i32 * 38;
                    let on = self.m.shape == s;
                    self.button(r(x + 8, yy, w - 16, 36), Select(s), ic, txt, "", on as i32);
                    if on {
                        c.icon(r(x + w - 44, yy, 30, 36), 0xe73e, 20, OR)
                    }
                }
            }
            M::Palette => self.palette(x, y),
            M::Custom => self.custom_color(x, y),
            M::Hotkeys => {
                self.btn(x + 7, y + 6, Shortcuts, 0xe76b, tr!(back), false);
                c.label(
                    r(x + 49, y + 6, w - 66, 36),
                    tr!(hotkeys),
                    17,
                    TXT,
                    0,
                    false,
                    true,
                );
                let mut top = y + 48;
                let mouse = self.m.logical(self.m.cursor);
                if self.m.system_photo {
                    let panel = r(x + 14, top, w - 28, 41);
                    self.hit(panel, CaptureDefaults, "MS-SCREENCLIP");
                    c.round(
                        panel,
                        8,
                        if panel.has(mouse) {
                            0xff514039
                        } else {
                            0xff3d332f
                        },
                    );
                    for dx in [0, 9] {
                        for dy in [0, 9] {
                            c.rect(r(x + 25 + dx, top + 13 + dy, 7, 7), OR);
                        }
                    }
                    c.label(
                        r(x + 51, top, 185, 41),
                        tr!(default_capture),
                        14,
                        TXT,
                        0,
                        false,
                        true,
                    );
                    c.label(
                        r(x + w - 186, top, 135, 41),
                        "Win + Shift + S",
                        14,
                        OR,
                        2,
                        false,
                        true,
                    );
                    c.icon(r(x + w - 45, top, 26, 41), 0xe8a7_0001, 16, OR);
                    top += 50;
                }
                let mut hint = if self.m.key_index.is_some() {
                    tr!(cancel_esc)
                } else {
                    tr!(keys_hint)
                };
                for (i, (_, ic, name)) in modes().into_iter().enumerate() {
                    let yy = top + i as i32 * 46;
                    let on = self.m.key_index == Some(i);
                    let chord = self.m.prefs.binding(i, self.m.system_photo);
                    let disabled = chord == crate::keys::Chord::OFF;
                    let busy = self.m.unavailable[i];
                    let field = r(x + 140, yy + 4, w - 226, 37);
                    self.hit(field, ChooseKey(i), "");
                    c.icon(r(x + 18, yy, 30, 45), ic, 20, if on { OR } else { TXT });
                    c.label(r(x + 51, yy, 85, 45), name, 14, TXT, 0, false, true);
                    c.round(
                        field,
                        8,
                        if on {
                            0xff42342f
                        } else if field.has(mouse) {
                            0xff383c44
                        } else {
                            0xff1a1c21
                        },
                    );
                    c.path(
                        field,
                        8,
                        if on || busy { OR } else { LINE },
                        if on { 1.5 } else { 1. },
                    );
                    let label = if on {
                        if self.m.held_mods == 0 {
                            tr!(press_keys).to_owned()
                        } else {
                            let mut held = crate::keys::MODS
                                .iter()
                                .filter(|(bit, _)| self.m.held_mods & bit != 0)
                                .map(|(_, name)| *name)
                                .collect::<Vec<_>>();
                            held.push("…");
                            held.join(" + ")
                        }
                    } else if busy {
                        tr!(unavailable).to_owned()
                    } else if i == 0 && disabled && self.m.system_photo {
                        tr!(add_shortcut).to_owned()
                    } else {
                        chord.label()
                    };
                    c.mid(
                        field,
                        &label,
                        14,
                        if on || busy {
                            OR
                        } else if disabled {
                            0xffadb1bc
                        } else {
                            TXT
                        },
                    );
                    for (left, cmd, icon, help, enabled) in [
                        (
                            x + w - 81,
                            ClearKey(i),
                            0xe711,
                            tr!(clear_key),
                            !disabled || on,
                        ),
                        (x + w - 48, DefaultKey(i), 0xe777, tr!(reset_key), true),
                    ] {
                        let b = r(left, yy + 6, 32, 33);
                        let hot = b.has(mouse) && enabled;
                        if enabled {
                            self.hit(b, cmd, help);
                        }
                        if hot {
                            c.round(b, 7, 0xff3e4148);
                            hint = help;
                        }
                        c.icon(
                            b,
                            icon,
                            17,
                            if hot {
                                OR
                            } else if enabled {
                                MUT
                            } else {
                                0xff636670
                            },
                        );
                    }
                }
                c.rect(r(x + 16, top + 191, w - 32, 1), LINE);
                c.mid(
                    r(x + 10, top + 196, w - 20, 34),
                    self.m.key_error.unwrap_or(hint),
                    13,
                    if self.m.key_error.is_some() { OR } else { MUT },
                );
            }
            M::Languages => {
                self.btn(x + 7, y + 6, Languages, 0xe76b, tr!(back), false);
                c.label(
                    r(x + 49, y + 6, w - 68, 36),
                    tr!(language),
                    17,
                    TXT,
                    0,
                    false,
                    true,
                );
                let mut names: Vec<_> = crate::i18n::LANGUAGES
                    .iter()
                    .map(|l| (l.code, l.native_name))
                    .collect();
                names.sort_by_key(|(_, name)| name.to_lowercase().replace('č', "c"));
                let rows = names.len().div_ceil(2);
                let choices = std::iter::once((crate::i18n::AUTO, tr!(system))).chain(names);
                c.rect(r(x + 16, y + 77, w - 32, 1), LINE);
                for (i, (code, label)) in choices.enumerate() {
                    let a = if i == 0 {
                        r(x + 8, y + 43, w - 16, 31)
                    } else {
                        let col = (i - 1) / rows;
                        let row = (i - 1) % rows;
                        r(
                            x + 8 + col as i32 * (w / 2 - 6),
                            y + 81 + row as i32 * 31,
                            w / 2 - 10,
                            30,
                        )
                    };
                    self.hit(a, Language(code), "");
                    let selected = self.m.prefs.language == code;
                    if selected || a.has(self.m.logical(self.m.cursor)) {
                        c.round(a, 8, if selected { 0xff50372d } else { 0xff3d3f46 });
                    }
                    c.label(
                        r(a.x + 11, a.y, a.w - 46, a.h),
                        label,
                        15,
                        if selected { OR } else { TXT },
                        0,
                        false,
                        selected,
                    );
                    if i == 0 {
                        c.label(
                            r(x + w - 190, a.y, 142, a.h),
                            crate::i18n::system_name(),
                            13,
                            MUT,
                            2,
                            false,
                            false,
                        );
                    }
                    if selected {
                        c.icon(r(a.x + a.w - 33, a.y, 29, a.h), 0xe73e, 18, OR);
                    }
                }
            }
            M::Settings => {
                c.label(
                    r(x + 16, y + 5, 200, 34),
                    tr!(settings),
                    17,
                    TXT,
                    0,
                    false,
                    true,
                );
                c.label(
                    r(x + w - 125, y + 6, 108, 32),
                    concat!("Sniply  ", env!("CARGO_PKG_VERSION")),
                    12,
                    MUT,
                    2,
                    false,
                    false,
                );
                let mouse = self.m.logical(self.m.cursor);
                for (i, (cmd, s, on)) in [
                    (Autostart, tr!(startup), self.m.startup),
                    (
                        Notifications,
                        tr!(notifications),
                        self.m.prefs.notifications,
                    ),
                    (Sound, tr!(audio), self.m.prefs.audio.system),
                    (Mic, tr!(mic), self.m.prefs.audio.mic),
                ]
                .into_iter()
                .enumerate()
                {
                    let yy = y + 38 + i as i32 * 29;
                    let row = r(x + 7, yy, w - 14, 29);
                    self.hit(row, cmd, "");
                    if row.has(mouse) {
                        c.round(row, 6, 0xff3d3d42)
                    }
                    c.text(r(x + 16, yy, w - 86, 29), s, 14, TXT);
                    c.round(
                        r(x + w - 58, yy + 4, 40, 22),
                        11,
                        if on { OR } else { LINE },
                    );
                    c.ellipse(
                        r(x + w - 54 + if on { 18 } else { 0 }, yy + 8, 14, 14),
                        if on { DARK } else { TXT },
                        0.,
                    );
                }
                c.text(r(x + 16, y + 156, 176, 28), tr!(fps), 14, TXT);
                self.frame_rates(x + w - 204, y + 156);
                c.text(r(x + 16, y + 188, 176, 28), tr!(delay), 14, TXT);
                for (i, d) in crate::keys::DELAYS.into_iter().enumerate() {
                    let state = if self.m.prefs.delay == d { 1 } else { 4 };
                    self.button(
                        r(x + w - 204 + i as i32 * 48, y + 188, 44, 28),
                        Delay(d),
                        0,
                        [
                            tr!(off),
                            tr!(two_seconds),
                            tr!(three_seconds),
                            tr!(five_seconds),
                        ][i],
                        "",
                        state,
                    )
                }
                c.text(r(x + 16, y + 220, 176, 28), tr!(cleanup), 14, TXT);
                for (i, hours) in crate::files::RETENTION.into_iter().enumerate() {
                    let state = if self.m.prefs.keep_hours == hours {
                        1
                    } else {
                        4
                    };
                    self.button(
                        r(x + w - 204 + i as i32 * 48, y + 220, 44, 28),
                        Retention(hours),
                        0,
                        [tr!(off), tr!(hour), tr!(day), tr!(week)][i],
                        tr!(retention),
                        state,
                    );
                }
                c.rect(r(x + 16, y + 254, w - 32, 1), LINE);
                let shortcut = if self.m.unavailable.contains(&true) {
                    tr!(conflict).to_owned()
                } else {
                    self.m.prefs.primary(self.m.system_photo).label()
                };
                for (offset, cmd, icon, name, detail) in [
                    (259, Languages, 0xe774, tr!(language), tr!(native_name)),
                    (291, Shortcuts, 0xe765, tr!(hotkeys), shortcut.as_str()),
                ] {
                    let yy = y + offset;
                    self.button(r(x + 8, yy, w - 16, 32), cmd, icon, name, "", 0);
                    c.label(
                        r(x + 185, yy, w - 230, 32),
                        detail,
                        13,
                        if cmd == Shortcuts && self.m.unavailable.contains(&true) {
                            OR
                        } else {
                            MUT
                        },
                        2,
                        false,
                        false,
                    );
                    c.icon(r(x + w - 38, yy, 26, 32), 0xe76c, 16, MUT);
                }
                if let Some(handler) = self.m.capture_handler.clone() {
                    let row = r(x + 8, y + 323, w - 16, 32);
                    self.button(row, CaptureDefaults, 0, "", "MS-SCREENCLIP", 0);
                    c.icon(r(x + 14, row.y, 28, 32), 0xe722, 20, TXT);
                    c.label(
                        r(x + 43, row.y, 207, 32),
                        tr!(default_capture),
                        14,
                        TXT,
                        0,
                        false,
                        true,
                    );
                    c.label(
                        r(x + 252, row.y, w - 296, 32),
                        &handler,
                        13,
                        if handler == "Sniply" { OR } else { MUT },
                        2,
                        false,
                        false,
                    );
                    c.icon(r(x + w - 38, row.y, 26, 32), 0xe8a7_0001, 16, MUT);
                }
                for (dy, cmd, icon, enabled, name, empty) in [
                    (
                        323,
                        SaveLast,
                        0xe74e,
                        self.m.last_png.is_some(),
                        tr!(save_last),
                        tr!(no_last),
                    ),
                    (
                        355,
                        VideoSave,
                        0xe714,
                        self.m.movie.is_some(),
                        tr!(save_video),
                        tr!(no_video),
                    ),
                ] {
                    let dy = dy + defaults_height;
                    if enabled {
                        self.button(r(x + 8, y + dy, w - 16, 32), cmd, icon, name, "", 0)
                    } else {
                        c.icon(r(x + 14, y + dy, 28, 32), icon, 20, 0xff9598a0);
                        c.text(r(x + 43, y + dy, w - 58, 32), empty, 14, 0xffa4a8b2);
                    }
                }
                self.button(
                    r(x + 8, y + 388 + defaults_height, w - 16, 33),
                    Exit,
                    0xe7e8,
                    tr!(exit),
                    "",
                    0,
                );
            }
            _ => {}
        }
    }
    fn floating(&mut self) {
        let c = self.c;
        let bounds = self.control_bounds();
        let x = bounds.x + bounds.w / 2;
        if let Some((text, _)) = &self.m.toast {
            let y = bounds.end().1 - 93;
            let w = (text.chars().count() as i32 * 8 + 32).min(bounds.w - 16);
            let a = r(x - w / 2, y, w, 32);
            surface(c, a);
            c.mid(a, text, 13, TXT)
        }
        if self.m.menu == crate::model::Menu::Closed
            && !self.m.cap.as_ref().is_some_and(|c| c.region.is_none())
            && self
                .m
                .hovered
                .is_some_and(|t| t.elapsed().as_millis() > 480)
        {
            if let Some((a, _, s)) = self.m.hit() {
                if !s.is_empty() {
                    let w = (s.chars().count() as i32 * 8 + 32).min(bounds.w - 16);
                    let b = r(
                        (a.x + (a.w - w) / 2).clamp(bounds.x + 8, bounds.end().0 - w - 8),
                        if a.y + 88 >= bounds.end().1 {
                            a.y - 41
                        } else {
                            a.y + a.h + 9
                        },
                        w,
                        31,
                    );
                    c.round(b, 8, 0xff34373e);
                    c.mid(b, s, 14, TXT);
                }
            }
        }
    }
    fn record_bar(&mut self) {
        let c = self.c;
        let rec = self.m.recording.as_ref().unwrap();
        if let Some(left) = rec.remaining(Instant::now()) {
            c.rect(r(0, 0, self.w, self.h), PANEL);
            c.ellipse(r(11, 10, 34, 34), OR, 0.);
            c.mid(r(11, 10, 34, 34), &left.max(1).to_string(), 18, DARK);
            c.text(r(58, 0, 160, 54), tr!(countdown), 15, TXT);
            self.sep(228, 9);
            self.btn(238, 9, Stop, 0xe711, tr!(stop_countdown), false);
            return;
        }
        let t = rec
            .paused
            .unwrap_or_else(Instant::now)
            .duration_since(rec.started)
            .as_secs();
        let paused = rec.paused.is_some();
        c.rect(r(0, 0, self.w, self.h), PANEL);
        c.ellipse(r(15, 21, 12, 12), if paused { OR } else { 0xffff4f41 }, 0.);
        c.mid(
            r(30, 0, 80, 54),
            &format!("{:02}:{:02}", t / 60, t % 60),
            17,
            TXT,
        );
        if rec.stopping {
            c.mid(r(110, 0, 170, 54), tr!(saving), 15, MUT);
            return;
        }
        self.btn(
            115,
            9,
            Pause,
            if paused { 0xe768 } else { 0xe769 },
            if paused { tr!(resume) } else { tr!(pause) },
            false,
        );
        self.button(
            r(165, 9, 109, 36),
            Stop,
            0xe71a,
            tr!(stop),
            tr!(stop_video),
            3,
        )
    }
}
fn clip(c: &Canvas, sel: &Selection) {
    if !sel.shaped() {
        c.clip(sel.area)
    } else {
        c.clip_form(
            sel.area,
            if sel.shape == Shape::Round {
                sel.radius
            } else {
                0
            },
            matches!(sel.shape, Shape::Circle | Shape::Oval),
            &sel.points,
        )
    }
}
pub fn render(m: &mut Model, w: i32, h: i32) -> Image {
    let mut out = if let Some(cap) = &m.cap {
        // Fit the widest toolbar and tallest menu even on a portrait screen.
        m.scale = m
            .scale
            .min(cap.monitor.w as f32 / 702.)
            .min(cap.monitor.h as f32 / 544.);
        cap.dim.clone()
    } else {
        Image::new(w, h, BG)
    };
    let k = m.scale;
    let ww = (w as f32 / k) as i32;
    let hh = (h as f32 / k) as i32;
    let s = m
        .cap
        .as_ref()
        .and_then(|cap| cap.region.clone().or_else(|| m.candidate(m.cursor)));
    if let (Some(sel), Some(cap)) = (&s, &m.cap) {
        if sel.area.w > 0 && sel.area.h > 0 {
            let a = sel.area;
            if a.intersect(cap.screen.area()) == a {
                if sel.shaped() {
                    let c = out.paint();
                    clip(&c, sel);
                    c.image(&cap.screen, cap.screen.area());
                } else {
                    for y in a.y..a.y + a.h {
                        let from = (y * cap.screen.w + a.x) as usize;
                        let to = from + a.w as usize;
                        out.pixels[from..to].copy_from_slice(&cap.screen.pixels[from..to]);
                    }
                }
            }
        }
    }
    let c = out.paint();
    if let Some(cap) = &m.cap {
        if let Some(sel) = &cap.region {
            m.view = sel.area;
        }
    }
    if let Some(doc) = m.doc() {
        clip(&c, &doc.selection);
        c.transform(m.view.x, m.view.y, 1.);
        for mark in &doc.marks {
            mark.draw(&c)
        }
        if let Some(st) = &m.stroke {
            st.draw(&c);
            if m.typing {
                let p = st.points[0];
                if st.text.is_empty() {
                    c.line(&[p, (p.0, p.1 + 32)], st.color, 2.)
                }
            }
        }
        c.unclip();
        c.transform(0, 0, 1.);
    }
    if let Some(sel) = &s {
        let a = sel.area;
        match sel.shape {
            Shape::Circle | Shape::Oval => c.ellipse(a, TXT, 1.5),
            Shape::Free => c.line(&sel.points, TXT, 1.5),
            _ => c.path(
                a,
                if sel.shape == Shape::Round {
                    sel.radius
                } else {
                    0
                },
                TXT,
                1.5,
            ),
        }
    }
    if let Some(mark) = m.selected().filter(|_| m.recording.is_none()) {
        let map = |p: P| (m.view.x + p.0, m.view.y + p.1);
        if mark.tool != crate::edit::Tool::Arrow {
            let b = mark.extent();
            let frame = bounds(map((b.x, b.y)), map(b.end())).pad(-2);
            c.path(frame, 1, 0x99000000, 3.);
            c.path(frame, 1, 0xccffffff, 1.);
        }
        let radius = (5. * k).round().max(4.) as i32;
        for (p, _) in mark.handles() {
            let (x, y) = map(p);
            let a = r(x - radius, y - radius, 2 * radius, 2 * radius);
            c.ellipse(a.pad(-1), 0xff26262a, 0.);
            c.ellipse(a, TXT, 0.);
            c.ellipse(a.pad(2), OR, 0.);
        }
    }
    m.buttons.clear();
    // Clip only the chrome. Selection pixels, strokes and their handles above
    // remain in virtual desktop coordinates and can cross monitor boundaries.
    if let Some(cap) = &m.cap {
        c.clip(cap.monitor);
    }
    c.transform(0, 0, k);
    let mut ui = Ui {
        m,
        c: &c,
        w: ww,
        h: hh,
    };
    if ui.m.recording.is_some() {
        ui.record_bar()
    } else {
        if ui.m.cap.is_some() {
            ui.selection()
        }
        ui.floating();
        ui.popup();
    }
    drop(c);
    out
}
