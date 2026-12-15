use crate::{draw::*, edit::*, video::*};
use std::time::Instant;
#[derive(Clone, Copy, PartialEq, Default)]
pub enum Mode {
    #[default]
    Photo,
    Video,
    Pick,
    Ocr,
}
pub fn modes() -> [(Mode, u32, &'static str); 4] {
    [
        (Mode::Photo, 0xe722, tr!(photo)),
        (Mode::Video, 0xe714, tr!(video)),
        (Mode::Pick, 0xef3c, tr!(picker)),
        (Mode::Ocr, 0xe8c1, tr!(text)),
    ]
}
#[derive(Clone, Copy, PartialEq, Default)]
pub enum Menu {
    #[default]
    Closed,
    Shapes,
    FrameRates,
    Palette,
    Custom,
    Settings,
    Hotkeys,
    Languages,
}
#[derive(Clone, Copy, PartialEq)]
pub enum Slider {
    Opacity,
    Width,
    Channel(u32),
}
pub enum Gesture {
    Mark(Handle, P, Mark),
    Slide(Slider, R, Option<Mark>),
}
#[derive(Clone, Copy, PartialEq)]
pub enum Action {
    Switch,
    Start(Mode),
    Select(Shape),
    Menu(Menu),
    Tool(Tool),
    Color(u32),
    Slider(Slider),
    Custom,
    ConfirmColor,
    Autostart,
    CaptureDefaults,
    Notifications,
    Languages,
    Language(&'static str),
    Delete,
    Undo,
    Redo,
    Copy,
    Save,
    Cancel,
    Record,
    Pause,
    Stop,
    Mic,
    Sound,
    Delay(u8),
    Fps(u8),
    Retention(u8),
    Shortcuts,
    ChooseKey(usize),
    ClearKey(usize),
    DefaultKey(usize),
    EditMode,
    SaveLast,
    Exit,
    Pin,
    VideoCopy,
    VideoSave,
    Folder,
    Nothing,
}
pub struct Capture {
    pub screen: Image,
    pub dim: Image,
    pub desktop: R,
    // Both are in capture pixels, relative to the virtual desktop origin.
    // The toolbar's display stays fixed while the pointer crosses displays.
    pub monitor: R,
    pub displays: Vec<R>,
    pub drag: Vec<P>,
    pub region: Option<Selection>,
    pub doc: Option<Doc>,
    pub windows: Vec<R>,
}
impl Capture {
    pub fn new(screen: Image, desktop: R, monitor: R, windows: Vec<R>) -> Self {
        let mut dim = screen.clone();
        for px in &mut dim.pixels {
            *px = 0xff000000 | ((*px & 0xfefefe) >> 1)
        }
        Self {
            screen,
            dim,
            desktop,
            monitor,
            displays: vec![monitor],
            drag: vec![],
            region: None,
            doc: None,
            windows,
        }
    }
    pub fn display_at(&self, point: P) -> R {
        self.displays
            .iter()
            .copied()
            .find(|display| display.has(point))
            .unwrap_or(self.monitor)
    }
    pub fn anchor_region(&mut self, area: R) {
        let overlap = |display: R| {
            let a = area.intersect(display);
            i64::from(a.w) * i64::from(a.h)
        };
        // A restored or moved selection can lie wholly on a different monitor.
        if overlap(self.monitor) == 0 {
            if let Some(display) = self
                .displays
                .iter()
                .copied()
                .filter(|d| overlap(*d) > 0)
                .max_by_key(|d| overlap(*d))
            {
                self.monitor = display;
            }
        }
    }
}
#[derive(Default)]
pub struct Model {
    pub prefs: crate::keys::Preferences,
    pub unavailable: [bool; 4],
    pub key_index: Option<usize>,
    pub held_mods: u32,
    pub system_photo: bool,
    pub key_error: Option<&'static str>,
    pub mode: Mode,
    pub shape: Shape,
    pub last: Option<Selection>,
    pub cap: Option<Capture>,
    pub recording: Option<Recording>,
    pub movie: Option<String>,
    pub tool: Tool,
    pub color: u32,
    pub marker_size: i32,
    pub marker_alpha: u32,
    pub gesture: Option<Gesture>,
    pub custom: u32,
    pub hex: String,
    pub startup: bool,
    pub capture_handler: Option<String>,
    pub size: i32,
    pub radius: i32,
    pub stroke: Option<Mark>,
    pub menu: Menu,
    pub menu_at: P,
    pub cursor: P,
    pub scale: f32,
    pub view: R,
    pub buttons: Vec<(R, Action, &'static str)>,
    pub toast: Option<(String, Instant)>,
    pub last_png: Option<Vec<u8>>,

    pub moving: Option<P>,
    pub hovered: Option<Instant>,
    pub typing: bool,
}
impl Model {
    pub fn new() -> Self {
        Self {
            size: 4,
            marker_size: 16,
            marker_alpha: 115,
            color: COLORS[7],
            radius: 28,
            scale: 1.,
            ..Default::default()
        }
    }
    pub fn doc(&self) -> Option<&Doc> {
        if self.mode == Mode::Video {
            return None;
        }
        self.cap.as_ref()?.doc.as_ref()
    }
    pub fn doc_mut(&mut self) -> Option<&mut Doc> {
        if self.mode == Mode::Video {
            return None;
        }
        self.cap.as_mut()?.doc.as_mut()
    }
    pub fn selected(&self) -> Option<&Mark> {
        self.doc()?.selected()
    }
    pub fn style(&self) -> (Tool, u32, i32) {
        if let Some(m) = self.selected() {
            return (m.tool, m.color, m.size);
        }
        if self.tool == Tool::Marker {
            (
                self.tool,
                (self.color & 0xffffff) | (self.marker_alpha << 24),
                self.marker_size,
            )
        } else {
            (self.tool, self.color, self.size)
        }
    }
    pub fn choose_tool(&mut self, t: Tool) {
        if let Some(d) = self.doc_mut() {
            d.selected = None
        }
        self.tool = t;
    }
    pub fn change_style(&mut self, color: u32, size: i32) {
        if let Some(d) = self.doc_mut() {
            if let Some(i) = d.selected {
                d.marks[i].color = color;
                d.marks[i].size = size;
                return;
            }
        }
        if self.tool == Tool::Marker {
            self.marker_size = size;
            self.marker_alpha = color >> 24;
            self.color = (self.color & 0xff000000) | (color & 0xffffff);
        } else {
            self.color = color;
            self.size = size
        }
    }
    pub fn set_rgb(&mut self, rgb: u32) {
        let old = self.selected().cloned();
        let (_, c, s) = self.style();
        self.change_style((c & 0xff000000) | (rgb & 0xffffff), s);
        if let (Some(d), Some(before)) = (self.doc_mut(), old) {
            d.finish_change(before, false);
        }
    }
    pub fn adjust(&mut self, point: P) {
        match &self.gesture {
            Some(Gesture::Mark(handle, start, old)) => {
                let Some(d) = self.doc() else { return };
                let Some(i) = d.selected else { return };
                let mark = old.changed(*handle, *start, self.point(point), d.base.area());
                self.doc_mut().unwrap().marks[i] = mark;
            }
            Some(Gesture::Slide(kind, area, _)) => {
                let k =
                    ((self.logical(point).0 - area.x) as f32 / (area.w - 1) as f32).clamp(0., 1.);
                let (tool, color, size) = self.style();
                match *kind {
                    Slider::Opacity => {
                        let alpha = ((1. - k) * 255.).round() as u32;
                        self.change_style((color & 0xffffff) | (alpha << 24), size);
                    }
                    Slider::Width => self
                        .change_style(color, 1 + (k * (tool.max_size() - 1) as f32).round() as i32),
                    Slider::Channel(shift) => {
                        self.hex.clear();
                        let value = (k * 255.).round() as u32;
                        self.custom = (self.custom & !(255 << shift)) | (value << shift);
                    }
                }
            }
            None => {}
        }
    }
    pub fn end_gesture(&mut self, cancel: bool) {
        let old = match self.gesture.take() {
            Some(Gesture::Mark(_, _, m)) | Some(Gesture::Slide(_, _, Some(m))) => m,
            _ => return,
        };
        if let Some(d) = self.doc_mut() {
            d.finish_change(old, cancel);
        }
    }
    pub fn reset(&mut self) {
        self.gesture = None;
        self.moving = None;
        self.stroke = None;
        self.typing = false;
    }
    pub fn point(&self, p: P) -> P {
        (p.0 - self.view.x, p.1 - self.view.y)
    }
    pub fn logical(&self, p: P) -> P {
        (
            (p.0 as f32 / self.scale) as i32,
            (p.1 as f32 / self.scale) as i32,
        )
    }
    pub fn hit(&self) -> Option<(R, Action, &'static str)> {
        let p = self.logical(self.cursor);
        self.buttons
            .iter()
            .rev()
            .copied()
            .find(|(a, _, _)| a.has(p))
    }
    pub fn feedback(&mut self, msg: impl Into<String>) {
        if self.prefs.notifications {
            self.note(msg)
        } else {
            self.toast = None
        }
    }
    pub fn note(&mut self, msg: impl Into<String>) {
        self.toast = Some((msg.into(), Instant::now()));
    }
    pub fn commit(&mut self) {
        self.typing = false;
        if let Some(mut mark) = self.stroke.take() {
            if mark.tool == Tool::Text {
                if mark.text.is_empty() {
                    return;
                }
                mark.text = mark.text.trim_end_matches('▏').to_string();
            }
            if matches!(
                mark.tool,
                Tool::Box | Tool::Oval | Tool::Cover | Tool::Arrow
            ) && mark.points.len() < 2
            {
                return;
            }
            if let Some(d) = self.doc_mut() {
                let select = matches!(
                    mark.tool,
                    Tool::Box | Tool::Oval | Tool::Cover | Tool::Arrow
                );
                d.add(mark);
                if select {
                    d.selected = Some(d.marks.len() - 1)
                }
            }
        }
    }
    pub fn candidate(&self, p: P) -> Option<Selection> {
        let c = self.cap.as_ref()?;
        let s = self.shape;
        let area = match s {
            Shape::All => c.screen.area(),
            Shape::Monitor => c.display_at(p),
            Shape::Window => *c.windows.iter().find(|a| a.has(p))?,
            Shape::Last => return self.last.clone(),
            _ => {
                return Some(Selection::from_drag(
                    *c.drag.first()?,
                    p,
                    s,
                    self.radius,
                    if s == Shape::Free {
                        c.drag.clone()
                    } else {
                        vec![]
                    },
                ))
            }
        };
        Some(Selection {
            area,
            shape: s,
            ..Default::default()
        })
    }
}
