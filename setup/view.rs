use crate::{brand, draw::*};
pub const WIDTH: i32 = 480;
pub const HEIGHT: i32 = 504;
const WHITE: u32 = 0xfff7f8fb;
const SOFT: u32 = 0xffcbd0dc;
const ORANGE: u32 = 0xffff9147;
const CARD: u32 = 0xff303239;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Stage {
    #[default]
    Ready,
    Busy,
    Done,
    Restart,
    Error(u32),
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Button {
    Language,
    Folder,
    Locale(usize),
    Close,
    StartMenu,
    Open,
    Desktop,
    Import,
    DefaultApp,
    Cancel,
    Primary,
}
impl Button {
    fn rect(self) -> R {
        match self {
            Self::Language => r(250, 9, 174, 30),
            Self::Locale(i) => r(20 + 222 * (i % 2) as i32, 65 + 35 * (i / 2) as i32, 218, 34),
            Self::Folder | Self::StartMenu | Self::Desktop | Self::Import | Self::DefaultApp => {
                unreachable!("option positions depend on the current setup page")
            }
            Self::Open => r(24, 443, 164, 38),
            Self::Close => r(436, 8, 32, 32),
            Self::Cancel => r(198, 443, 100, 38),
            Self::Primary => r(308, 443, 148, 38),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Shortcuts {
    pub menu: bool,
    pub desktop: bool,
}
impl Default for Shortcuts {
    fn default() -> Self {
        Self {
            menu: true,
            desktop: false,
        }
    }
}
#[derive(Default)]
pub struct View {
    pub languages: bool,
    pub selected: usize,
    pub dir: std::path::PathBuf,
    pub shortcuts: Shortcuts,
    pub can_import: bool,
    pub import: bool,
    pub import_failed: bool,
    pub request_default: bool,
    pub is_default: bool,
    pub defaults_failed: bool,
    pub tick: i32,
    pub keys: [crate::keys::Chord; 4],
    pub repair: bool,
    pub stage: Stage,
    pub hot: Option<Button>,
    pub focus: Option<Button>,
    pub pressed: Option<Button>,
}
impl View {
    pub fn pending_choice(&self) -> bool {
        self.stage == Stage::Done && self.request_default && !self.is_default
    }
    // On the options page, edit the checkbox only. After success, the
    // same row is a link for reopening Settings if the user closed it.
    pub fn default_action(&mut self) -> bool {
        if matches!(self.stage, Stage::Ready | Stage::Error(_)) {
            self.request_default ^= true;
        }
        self.pending_choice()
    }
    pub fn update_default(&mut self, current: bool) {
        self.is_default = current;
        if current {
            self.defaults_failed = false;
            if self.stage == Stage::Done && self.focus == Some(Button::DefaultApp) {
                self.focus = None;
            }
        }
    }
    fn card(&self) -> (i32, i32, i32) {
        if matches!(self.stage, Stage::Done | Stage::Restart) && !self.pending_choice() {
            (279, 66, 2)
        } else if self.repair || self.pending_choice() {
            (279, 46, 3)
        } else if self.can_import {
            (267, 32, 5)
        } else {
            (267, 39, 4)
        }
    }
    pub fn rect(&self, b: Button) -> R {
        let (top, row, rows) = self.card();
        let index = match b {
            Button::Folder => 0,
            Button::StartMenu => 1,
            Button::Desktop => 2,
            Button::Import => 3,
            Button::DefaultApp => rows - 1,
            _ => return b.rect(),
        };
        r(24, top + index * row, 432, row)
    }
    pub fn choices(&self) -> Vec<Button> {
        use Button::*;
        if self.stage == Stage::Busy {
            return vec![];
        }
        let mut v = vec![Language];
        if self.languages {
            v.extend((0..=crate::i18n::LANGUAGES.len()).map(Locale));
            v.push(Close);
            return v;
        }
        if matches!(self.stage, Stage::Ready | Stage::Error(_)) && !self.repair {
            v.extend([Folder, StartMenu, Desktop]);
            if self.can_import {
                v.push(Import)
            }
        }
        if matches!(self.stage, Stage::Ready | Stage::Error(_)) || self.pending_choice() {
            v.push(DefaultApp);
        }
        if matches!(self.stage, Stage::Done | Stage::Restart) {
            v.push(Open)
        }
        if self.stage != Stage::Restart {
            v.push(Cancel)
        }
        v.extend([Primary, Close]);
        v
    }
    pub fn hit(&self, p: P) -> Option<Button> {
        self.choices().into_iter().find(|i| self.rect(*i).has(p))
    }
    pub fn tab(&mut self, back: bool) {
        let v = self.choices();
        if v.is_empty() {
            return;
        }
        let i = v
            .iter()
            .position(|b| self.focus == Some(*b))
            .map(|n| if back { n + v.len() - 1 } else { n + 1 })
            .unwrap_or(0);
        self.focus = Some(v[i % v.len()]);
    }
    pub fn choose(&mut self, i: usize) {
        crate::i18n::select(if i == 0 {
            crate::i18n::AUTO
        } else {
            crate::i18n::LANGUAGES[i - 1].code
        });
        self.selected = i;
        self.languages = false;
        self.focus = None;
        self.hot = None;
    }
    pub fn render(&self, k: f32, art: &Image) -> Image {
        use Button::*;
        use Stage::*;
        let t = crate::i18n::strings();
        let hot = |b| self.hot == Some(b);
        let mut image = Image::new(
            (WIDTH as f32 * k).round() as i32,
            (HEIGHT as f32 * k).round() as i32,
            0xff24262c,
        );
        let c = image.paint();
        c.transform(0, 0, k);
        let bold = |rect, text, size| c.label(rect, text, size, WHITE, 0, false, true);
        brand::draw(&c, r(19, 12, 24, 24), k);
        bold(r(51, 0, 56, 48), "Sniply", 15);
        c.text(r(111, 1, 125, 48), env!("CARGO_PKG_VERSION"), 13, SOFT);
        c.round(
            Language.rect(),
            8,
            if hot(Language) { 0xff454851 } else { CARD },
        );
        c.icon(r(259, 9, 18, 30), 0xe774, 16, WHITE);
        c.mid(r(277, 9, 122, 30), t.native_name, 13, WHITE);
        c.icon(r(398, 9, 18, 30), 0xe70d, 14, SOFT);
        if hot(Close) {
            c.round(Close.rect(), 8, 0xffbc3844)
        }
        c.icon(Close.rect(), 0xe711, 16, WHITE);
        if self.languages {
            c.round(r(14, 58, 452, 431), 12, CARD);
            for i in 0..=crate::i18n::LANGUAGES.len() {
                let b = Locale(i);
                let a = b.rect();
                let active = i == self.selected;
                if active || hot(b) {
                    c.round(a.pad(1), 7, if active { 0xff54392e } else { 0xff41434d });
                }
                let name = if i == 0 {
                    t.system
                } else {
                    crate::i18n::LANGUAGES[i - 1].native_name
                };
                c.text(
                    r(a.x + 12, a.y, 178, a.h),
                    name,
                    14,
                    if active { ORANGE } else { WHITE },
                );
                if active {
                    c.icon(r(a.x + 187, a.y, 22, a.h), 0xe73e, 16, ORANGE);
                }
            }
            if let Some(b) = self.focus {
                c.path(b.rect().pad(1), 7, WHITE, 1.)
            }
            drop(c);
            return image;
        }
        let area = r(24, 53, 432, 136);
        c.clip_form(area, 14, false, &[]);
        c.image(art, area);
        c.rect(r(24, 53, 123, 136), 0x650f0d26);
        c.rect(r(333, 53, 123, 136), 0x650f0d26);
        c.rect(r(147, 53, 186, 20), 0x650f0d26);
        c.rect(r(147, 169, 186, 20), 0x650f0d26);
        c.unclip();
        c.path(r(147, 73, 186, 96), 1, 0xcaffffff, 1.);
        for (x, y, a, b) in [
            (147, 73, 1, 1),
            (333, 73, -1, 1),
            (147, 169, 1, -1),
            (333, 169, -1, -1),
        ] {
            c.line(&[(x, y + 11 * b), (x, y), (x + 11 * a, y)], WHITE, 3.);
        }
        let arrow = [(326, 155), (351, 171), (340, 173), (335, 183), (326, 155)];
        c.line(&arrow, 0xff302232, 4.);
        c.poly(&arrow, 0xffffffff);
        let success = matches!(self.stage, Done | Restart);
        let heading = match self.stage {
            Ready if self.repair => t.setup_repair_title,
            Ready => t.setup_title,
            Busy => t.setup_progress,
            Done | Restart => t.setup_success,
            Error(1618) => t.setup_busy,
            Error(32) => t.setup_quit,
            Error(_) => t.setup_failure,
        };
        bold(
            r(24, 201, 432, 36),
            heading,
            if heading.chars().count() > 29 { 20 } else { 24 },
        );
        let subtitle = match self.stage {
            Error(32) => t.setup_exit_hint.into(),
            Error(1618) => t.setup_wait.into(),
            Error(5 | 267 | 1303 | 1327 | 1606 | 1632) => t.setup_invalid.into(),
            Error(code) => format!("{} {code}", t.setup_error),
            Restart => t.setup_restart.into(),
            Done if self.defaults_failed => t.open_defaults_failed.into(),
            Done if self.import_failed => t.setup_import_failed.into(),
            Done if self.import => t.setup_imported.into(),
            Done if self.shortcuts.menu => t.setup_start.into(),
            Done => self.dir.display().to_string(),
            Ready if self.request_default && !self.is_default => t.setup_confirm.into(),
            Ready if self.is_default => t.setup_already.into(),
            _ => t.setup_about.into(),
        };
        c.text(
            r(24, 237, 432, 25),
            &subtitle,
            if subtitle.chars().count() > 51 {
                12
            } else {
                14
            },
            SOFT,
        );
        let extra = self.can_import && !self.repair && !success;
        let (top, row, rows) = self.card();
        c.round(r(24, top, 432, rows * row), 11, CARD);
        for i in 1..rows {
            c.rect(r(39, top + i * row, 402, 1), 0xff454850);
        }
        if success {
            for (i, (key, label)) in [(1, t.photo), (2, t.video)].into_iter().enumerate() {
                let y = top + (row - 48) / 2 + i as i32 * row;
                c.icon(
                    r(39, y, 23, 48),
                    if i == 0 { 0xe722 } else { 0xe714 },
                    20,
                    ORANGE,
                );
                c.text(r(76, y, 152, 48), label, 15, WHITE);
                c.label(
                    r(229, y, 208, 48),
                    &if i == 0 && self.is_default {
                        crate::keys::SYSTEM_SNIP
                    } else {
                        self.keys[key - 1]
                    }
                    .label(),
                    14,
                    SOFT,
                    2,
                    false,
                    false,
                );
            }
            if self.pending_choice() {
                let a = self.rect(DefaultApp);
                if hot(DefaultApp) {
                    c.round(a.pad(3), 9, 0xff463831);
                }
                c.icon(r(39, a.y, 23, row), 0xe722, 20, ORANGE);
                c.label(
                    r(76, a.y, 321, row),
                    "MS-SCREENCLIP  →  Sniply",
                    14,
                    ORANGE,
                    0,
                    false,
                    true,
                );
                c.icon(r(409, a.y, 24, row), 0xe8a7_0001, 18, ORANGE);
            }
        } else {
            let editable = !self.repair && self.stage != Busy;
            if editable && hot(Folder) {
                c.round(self.rect(Folder).pad(3), 9, 0xff3d4049)
            }
            c.icon(r(39, top, 23, row), 0xe838, 20, ORANGE);
            let name = self.dir.to_string_lossy();
            let width = if editable { 255 } else { 369 };
            let limit = if editable { 33 } else { 48 };
            if name.chars().count() <= limit {
                c.text(r(72, top, width, row), &name, 13, WHITE);
            } else {
                let mut split = name.char_indices().nth(limit - 1).unwrap().0;
                if let Some(pos) = name[..split].rfind('\\').filter(|&p| p > 10) {
                    split = pos + 1
                }
                let (head, rest) = name.split_at(split);
                let tail = if rest.chars().count() > limit {
                    format!(
                        "…{}",
                        rest.chars()
                            .skip(rest.chars().count() - limit + 2)
                            .collect::<String>()
                    )
                } else {
                    rest.to_owned()
                };
                c.text(r(72, top + row / 2 - 17, width, 17), head, 12, SOFT);
                c.text(r(72, top + row / 2, width, 17), &tail, 12, WHITE);
            }
            if editable {
                let a = r(335, top + (row - 28) / 2, 112, 28);
                c.round(a, 7, if hot(Folder) { 0xff5d4235 } else { 0xff43454e });
                c.mid(
                    a,
                    t.setup_change,
                    13,
                    if hot(Folder) { ORANGE } else { WHITE },
                );
            }
            if self.repair {
                c.icon(r(39, top + row, 23, row), 0xe73e, 18, ORANGE);
                c.text(r(76, top + row, 365, row), t.setup_keep, 14, WHITE);
            } else {
                for (b, icon, label, on) in [
                    (StartMenu, 0xe700, t.setup_menu, self.shortcuts.menu),
                    (Desktop, 0xe7f4, t.setup_desktop, self.shortcuts.desktop),
                    (Import, 0xe713, t.setup_import, self.import),
                ] {
                    if b == Import && !extra {
                        continue;
                    }
                    let a = self.rect(b);
                    if hot(b) {
                        c.round(a.pad(3), 9, 0xff373a42)
                    }
                    if b == StartMenu {
                        for dx in [0, 9] {
                            for dy in [0, 9] {
                                c.round(r(42 + dx, a.y + a.h / 2 - 8 + dy, 7, 7), 1, SOFT);
                            }
                        }
                    } else {
                        c.icon(r(39, a.y, 23, a.h), icon, 19, SOFT);
                    }
                    c.text(r(76, a.y, 308, a.h), label, 14, WHITE);
                    let y = a.y + a.h / 2 - 10;
                    c.round(r(399, y, 39, 20), 10, if on { ORANGE } else { 0xff565a65 });
                    c.ellipse(
                        r(if on { 421 } else { 402 }, y + 3, 14, 14),
                        if on { 0xff311d0e } else { WHITE },
                        0.,
                    );
                }
            }
            let a = self.rect(DefaultApp);
            if hot(DefaultApp) {
                c.round(a.pad(3), 9, 0xff3d4049);
            }
            let accent = if self.request_default { ORANGE } else { SOFT };
            c.icon(r(39, a.y, 23, row), 0xe722, 19, accent);
            c.text(r(76, a.y, 206, row), t.setup_default, 14, WHITE);
            c.label(
                r(282, a.y, 109, row),
                "Win + Shift + S",
                13,
                accent,
                2,
                false,
                false,
            );
            let check = r(409, a.y + (a.h - 20) / 2, 20, 20);
            if self.request_default {
                c.round(check, 5, ORANGE);
                c.icon(check, 0xe73e, 16, 0xff301706);
            } else {
                c.path(check, 5, SOFT, 1.4);
            }
        }
        if self.stage == Busy {
            c.round(r(24, 460, 432, 5), 2, 0xff535660);
            c.round(
                r(24 + (32 - (self.tick - 32).abs()) * 10, 460, 112, 5),
                2,
                ORANGE,
            );
        } else {
            if success {
                c.round(
                    Open.rect(),
                    9,
                    if hot(Open) { 0xff474a54 } else { 0xff383a42 },
                );
                c.label(Open.rect(), t.folder, 14, WHITE, 1, false, true);
            }
            if self.stage != Restart {
                c.round(
                    Cancel.rect(),
                    9,
                    if hot(Cancel) { 0xff474a54 } else { 0xff383a42 },
                );
                c.label(
                    Cancel.rect(),
                    if success { t.close } else { t.cancel },
                    14,
                    WHITE,
                    1,
                    false,
                    true,
                );
            }
            c.round(
                Primary.rect(),
                9,
                if self.pressed == Some(Primary) {
                    0xffee8036
                } else if hot(Primary) {
                    0xffffa364
                } else {
                    ORANGE
                },
            );
            let title = match self.stage {
                Done => t.setup_launch,
                Restart => t.close,
                Error(_) => t.setup_retry,
                _ if self.repair => t.setup_repair,
                _ => t.setup_install,
            };
            c.label(Primary.rect(), title, 14, 0xff291608, 1, false, true);
            if let Some(b) = self.focus {
                c.path(self.rect(b).pad(-3), 10, WHITE, 1.)
            }
        }
        drop(c);
        image
    }
}
// Layered ridgelines with a soft sunset. Draw once per DPI change.
pub fn panorama(k: f32) -> Image {
    let mut img = Image::new((432. * k).round() as i32, (136. * k).round() as i32, 0);
    let mix = |a: f32, b: f32, t: f32| a + (b - a) * t.clamp(0., 1.);
    let mut seed = 19u32;
    for x in 0..img.w {
        let u = x as f32 / k;
        let levels = [
            (72., 0xffb54d50),
            (85., 0xff873b50),
            (105., 0xff512d4b),
            (127., 0xff2b243e),
        ]
        .map(|(h, color): (f32, u32)| {
            let ridge = (u - 222.).abs() * 0.16;
            let mut y = h - ridge;
            for j in 0..6 {
                let m = 2.1f32.powi(j);
                y += (u * 0.042 * m + h * 0.36).sin() * 11. / m;
            }
            (y, color)
        });
        for y in 0..img.h {
            let v = y as f32 / k;
            let d = ((u - 252.).powi(2) + (v - 55.).powi(2)).sqrt();
            let t = 1. - d / 255. + v / 190.;
            let mut rgb = [
                mix(136., 255., t * 1.6),
                mix(51., 154., t),
                mix(111., 75., t),
            ];
            if d < 21. {
                rgb = [255., 241., 179.]
            }
            for (level, color) in levels {
                if v > level {
                    rgb = [16, 8, 0].map(|s| ((color >> s) & 255u32) as f32 + (v - level) * 0.21)
                }
            }
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let grain = ((seed >> 24) as f32 - 127.) * 0.04;
            let [r, g, b] = rgb.map(|c| (c + grain).clamp(0., 255.) as u32);
            img.pixels[(y * img.w + x) as usize] = 0xff000000 | (r << 16) | (g << 8) | b;
        }
    }
    img
}
