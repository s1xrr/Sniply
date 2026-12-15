use crate::keys::{Bindings, Chord, Preferences, DEFAULTS};
use crate::notice::{Click, Kind, Notice};
use crate::{draw::*, edit::*, model::*, transfer as tr, ui, video::*};
use std::{
    cell::RefCell,
    collections::VecDeque,
    mem::size_of,
    ptr::null_mut,
    sync::{
        atomic::Ordering,
        mpsc::{channel, Receiver, Sender},
    },
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::{Dwm::*, Gdi::*},
    System::{LibraryLoader::GetModuleHandleW, Threading::CreateMutexW},
    UI::{HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};
const CLASS: &str = "Sniply.Window.010";
const VERSION_PROP: &str = concat!("Sniply.", env!("CARGO_PKG_VERSION"));

#[cfg(all(test, feature = "stress"))]
#[path = "stress.rs"]
mod stress;
const CACHE_TIMER: usize = 2;
const WAKE: u32 = WM_APP + 9;
const AGAIN: u32 = WM_APP + 10;
const ASSOCIATIONS: u32 = WM_APP + 12;
const SCREENCLIP: u32 = WM_APP + 11;
type Event = (HWND, u32, usize, isize);
thread_local! {static QUEUE:RefCell<VecDeque<Event>>=const{RefCell::new(VecDeque::new())};}
// WM_SETCURSOR is synchronous. Keep just the last painted hit regions here,
// independent of the action queue and without borrowing App from the window proc.
#[derive(Default)]
struct CursorMap {
    window: HWND,
    scale: f32,
    canvas: R,
    drag: bool,
    pointer: bool,
    resize: Vec<(R, *const u16)>,
    buttons: Vec<(R, bool)>,
}
impl CursorMap {
    fn update(&mut self, window: HWND, m: &Model, drag: bool) {
        self.window = window;
        self.scale = m.scale;
        self.canvas = if let Some(c) = &m.cap {
            c.screen.area()
        } else {
            R::default()
        };
        self.drag = drag;
        self.pointer = m.tool == Tool::Pointer && m.doc().is_some();
        self.resize.clear();
        if let Some(mark) = m.selected().filter(|_| m.recording.is_none()) {
            let radius = (8. * m.scale).round() as i32;
            for (p, handle) in mark.handles() {
                let x = m.view.x + p.0;
                let y = m.view.y + p.1;
                let cursor = match handle {
                    Handle::Edge(0, _) => IDC_SIZENS,
                    Handle::Edge(_, 0) => IDC_SIZEWE,
                    Handle::Edge(i, j) if i == j => IDC_SIZENWSE,
                    Handle::Edge(_, _) => IDC_SIZENESW,
                    _ => IDC_SIZEALL,
                };
                self.resize
                    .push((r(x - radius, y - radius, radius * 2, radius * 2), cursor));
            }
        }
        self.buttons.clear();
        self.buttons.extend(
            m.buttons
                .iter()
                .map(|(r, a, _)| (*r, *a != Action::Nothing)),
        );
    }
    fn icon(&self, p: P) -> *const u16 {
        if self.drag {
            return IDC_CROSS;
        }
        let pt = (
            (p.0 as f32 / self.scale) as i32,
            (p.1 as f32 / self.scale) as i32,
        );
        if let Some((_, clickable)) = self.buttons.iter().rev().find(|(area, _)| area.has(pt)) {
            return if *clickable { IDC_HAND } else { IDC_ARROW };
        }
        if let Some((_, cursor)) = self.resize.iter().find(|(area, _)| area.has(p)) {
            return *cursor;
        }
        if self.canvas.has(p) && !self.pointer {
            IDC_CROSS
        } else {
            IDC_ARROW
        }
    }
}
thread_local! {static POINTER:RefCell<CursorMap>=RefCell::new(CursorMap::default());}
unsafe fn client_cursor(h: HWND, after_paint: bool) -> bool {
    let mut point = POINT::default();
    if GetCursorPos(&mut point) == 0
        || (after_paint && WindowFromPoint(point) != h)
        || ScreenToClient(h, &mut point) == 0
    {
        return false;
    }
    if after_paint {
        let mut rc = RECT::default();
        if GetClientRect(h, &mut rc) == 0 || !rect(rc).has((point.x, point.y)) {
            return false;
        }
    }
    let id = POINTER.with(|state| {
        let state = state.borrow();
        (state.window == h).then(|| state.icon((point.x, point.y)))
    });
    let Some(id) = id else { return false };
    let icon = LoadCursorW(null_mut(), id);
    if icon.is_null() {
        return false;
    }
    if GetCursor() != icon {
        SetCursor(icon);
    }
    true
}
pub(crate) unsafe extern "system" fn proc(h: HWND, msg: u32, w: usize, l: isize) -> isize {
    match msg {
        WM_SETCURSOR
            if w == h as usize && l as u16 as u32 == HTCLIENT && client_cursor(h, false) =>
        {
            return 1
        }
        WM_NCDESTROY => {
            POINTER.with(|state| {
                if state.borrow().window == h {
                    *state.borrow_mut() = CursorMap::default()
                }
            });
            return DefWindowProcW(h, msg, w, l);
        }
        WM_ACTIVATEAPP if w == 0 => {
            QUEUE.with(|q| q.borrow_mut().push_back((h, msg, w, l)));
            return DefWindowProcW(h, msg, w, l);
        }
        WM_KILLFOCUS | WM_CANCELMODE => {
            QUEUE.with(|q| q.borrow_mut().push_back((h, msg, w, l)));
            return DefWindowProcW(h, msg, w, l);
        }
        WM_ERASEBKGND => return 1,
        WM_DPICHANGED => return 0,
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            BeginPaint(h, &mut ps);
            EndPaint(h, &ps);
        }
        WM_SYSKEYDOWN if w == VK_F10 as usize && l & (1 << 29) == 0 => {
            QUEUE.with(|q| q.borrow_mut().push_back((h, WM_KEYDOWN, w, l)));
            return 0;
        }
        WM_LBUTTONDBLCLK | WM_SIZE | WM_CLOSE | WM_HOTKEY | WM_KEYDOWN | WM_CHAR | WM_TIMER
        | WM_LBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONDOWN | WM_MOUSEMOVE | WM_MOUSEWHEEL
        | WM_MBUTTONDOWN | WM_MBUTTONUP | WM_CAPTURECHANGED | WAKE | AGAIN | ASSOCIATIONS
        | WM_SETTINGCHANGE | SCREENCLIP | WM_DISPLAYCHANGE => {}
        _ => return DefWindowProcW(h, msg, w, l),
    }
    QUEUE.with(|q| q.borrow_mut().push_back((h, msg, w, l)));
    0
}
fn rect(a: RECT) -> R {
    r(a.left, a.top, a.right - a.left, a.bottom - a.top)
}
unsafe fn desktop() -> R {
    r(
        GetSystemMetrics(SM_XVIRTUALSCREEN),
        GetSystemMetrics(SM_YVIRTUALSCREEN),
        GetSystemMetrics(SM_CXVIRTUALSCREEN),
        GetSystemMetrics(SM_CYVIRTUALSCREEN),
    )
}
unsafe fn pos() -> POINT {
    let mut p = POINT::default();
    GetCursorPos(&mut p);
    p
}
unsafe fn monitor(p: POINT) -> R {
    let mut mi = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        ..Default::default()
    };
    GetMonitorInfoW(MonitorFromPoint(p, MONITOR_DEFAULTTONEAREST), &mut mi);
    rect(mi.rcMonitor)
}
unsafe fn capture_displays(cap: &mut Capture) {
    unsafe extern "system" fn collect(_: HMONITOR, _: HDC, a: *mut RECT, data: LPARAM) -> i32 {
        let cap = &mut *(data as *mut Capture);
        let display = rect(*a).offset(-cap.desktop.x, -cap.desktop.y);
        if display.w > 0 && display.h > 0 && !cap.displays.contains(&display) {
            cap.displays.push(display);
        }
        1
    }
    EnumDisplayMonitors(
        null_mut(),
        std::ptr::null(),
        Some(collect),
        cap as *mut Capture as LPARAM,
    );
}
// A native popup (including a tray menu) prevents foreground activation.
// Remember its owner before capture, then dismiss only that same menu after
// freezing both the pixels and the window list used for window selection.
fn menu_owner(info: &GUITHREADINFO) -> Option<HWND> {
    let menus = GUI_INMENUMODE | GUI_POPUPMENUMODE | GUI_SYSTEMMENUMODE;
    (info.flags & menus != 0 && !info.hwndMenuOwner.is_null()).then_some(info.hwndMenuOwner)
}

unsafe fn active_menu() -> Option<HWND> {
    let mut info = GUITHREADINFO {
        cbSize: size_of::<GUITHREADINFO>() as u32,
        ..Default::default()
    };
    if GetGUIThreadInfo(0, &mut info) == 0 {
        return None;
    }
    menu_owner(&info)
}

unsafe fn dismiss_captured_menu(owner: HWND) {
    if active_menu() != Some(owner) {
        return;
    }
    // Do not wait indefinitely on a busy application or synthesize key presses.
    if SendMessageTimeoutW(
        owner,
        WM_CANCELMODE,
        0,
        0,
        SMTO_ABORTIFHUNG | SMTO_BLOCK | SMTO_ERRORONEXIT,
        75,
        null_mut(),
    ) == 0
    {
        return;
    }
    // The owner may return from its window procedure before TrackPopupMenu exits.
    let deadline = Instant::now() + Duration::from_millis(60);
    while active_menu() == Some(owner) && Instant::now() < deadline {
        thread::sleep(Duration::from_millis(2));
    }
}

unsafe fn visible_windows(d: R) -> Vec<R> {
    let mut v = vec![];
    let mut h = GetTopWindow(null_mut());
    for _ in 0..1024 {
        if h.is_null() {
            break;
        }
        if IsWindowVisible(h) != 0 && IsIconic(h) == 0 {
            let mut a = RECT::default();
            let mut cloak = 0u32;
            DwmGetWindowAttribute(h, DWMWA_CLOAKED as u32, (&mut cloak as *mut u32).cast(), 4);
            if cloak == 0
                && (DwmGetWindowAttribute(
                    h,
                    DWMWA_EXTENDED_FRAME_BOUNDS as u32,
                    (&mut a as *mut RECT).cast(),
                    16,
                ) == 0
                    || GetWindowRect(h, &mut a) != 0)
            {
                let b = rect(a).intersect(d).offset(-d.x, -d.y);
                if b.w > 10 && b.h > 10 {
                    v.push(b)
                }
            }
        }
        h = GetWindow(h, GW_HWNDNEXT);
    }
    v
}
enum ResultMsg {
    Clip(usize, Result<(tr::Clip, String), String>),
    Movie(Result<String, String>),
}
struct Pending(Instant, tr::Clip, String);
struct App {
    m: Model,
    bindings: Bindings,
    main: HWND,
    over: HWND,
    panel: HWND,
    notice: Option<Notice>,
    pins: Vec<crate::pin::Pin>,
    send: Sender<ResultMsg>,
    recv: Receiver<ResultMsg>,
    pending: Option<Pending>,
    worker: bool,
    next: Option<(usize, Image, bool)>,
    seq: usize,
    dirty: bool,
    done: bool,
    tip: bool,
    last_tick: Instant,
    down: bool,
}
impl App {
    fn new(main: HWND, over: HWND, send: Sender<ResultMsg>, recv: Receiver<ResultMsg>) -> Self {
        Self {
            main,
            over,
            panel: null_mut(),
            notice: None,
            pins: vec![],
            m: Model::new(),
            bindings: Bindings::default(),
            send,
            recv,
            pending: None,
            worker: false,
            next: None,
            seq: 0,
            done: false,
            dirty: true,
            tip: false,
            last_tick: Instant::now(),
            down: false,
        }
    }

    fn dismiss(&mut self) {
        self.notice = None;
        if !self.panel.is_null() {
            unsafe {
                ShowWindow(self.panel, SW_HIDE);
            }
        }
    }
    fn notify(&mut self, kind: Kind, text: impl Into<String>) {
        self.dismiss();
        self.m.toast = None;
        if !self.m.prefs.notifications || self.m.cap.is_some() || self.m.recording.is_some() {
            return;
        }
        let mut n = Notice::new(kind, text.into());
        unsafe { n.show(self.panel) }
        self.notice = Some(n);
    }
    unsafe fn notice_event(&mut self, msg: u32, l: isize) {
        let p = (l as i16 as i32, (l >> 16) as i16 as i32);
        let Some(n) = &mut self.notice else { return };
        match msg {
            WM_PAINT => n.render().blit(self.panel),
            WM_MOUSEMOVE => n.hover(self.panel, p),
            WM_CLOSE => self.dismiss(),
            WM_LBUTTONUP => {
                let k = n.kind;
                match n.hit(p) {
                    Some(Click::Close) => self.dismiss(),
                    Some(Click::Save) if k == Kind::Movie => {
                        self.dismiss();
                        self.action(Action::VideoSave)
                    }
                    Some(Click::Save) => self.save_last(),
                    Some(Click::Folder) => {
                        self.dismiss();
                        self.action(Action::Folder)
                    }
                    None => {}
                }
            }
            _ => {}
        }
    }
    unsafe fn save_last(&mut self) {
        if self.m.last_png.is_none() {
            return;
        }
        if self.m.cap.is_some() {
            self.back()
        }
        let Some(path) = tr::save_as(std::ptr::null_mut(), false) else {
            if let Some(n) = self.notice.as_mut() {
                n.until = Instant::now() + Duration::from_secs(10)
            }
            return;
        };
        let ok = self
            .m
            .last_png
            .as_ref()
            .is_some_and(|bytes| std::fs::write(path, bytes).is_ok());
        if ok {
            self.notify(Kind::Info, tr!(shot_saved))
        } else {
            self.notify(Kind::Shot, tr!(png_failed))
        }
    }
    fn toggle_editing(&mut self) {
        self.m.prefs.editing ^= true;
        if !self.m.prefs.save() {
            self.m.note(tr!(edit_session))
        }
    }

    fn win(&self) -> HWND {
        if self.m.cap.is_some() || self.m.recording.is_some() {
            self.over
        } else {
            self.main
        }
    }
    unsafe fn paint(&mut self) {
        let h = self.win();
        if h == self.main || IsWindowVisible(h) == 0 {
            return;
        }
        let mut rc = RECT::default();
        GetClientRect(h, &mut rc);
        let a = rect(rc);
        if a.w < 1 || a.h < 1 {
            return;
        }
        let mut k = (GetDpiForWindow(h) as f32 / 96.).max(1.);
        if let Some(cap) = &self.m.cap {
            // The overlay may span monitors with different DPI settings. Size the controls
            // for the display hosting the toolbar, independently of the desktop bounds.
            let monitor = cap.monitor.offset(cap.desktop.x, cap.desktop.y);
            let center = POINT {
                x: monitor.x + monitor.w / 2,
                y: monitor.y + monitor.h / 2,
            };
            let (mut dx, mut dy) = (96, 96);
            if GetDpiForMonitor(
                MonitorFromPoint(center, MONITOR_DEFAULTTONEAREST),
                0,
                &mut dx,
                &mut dy,
            ) == 0
            {
                k = (dx as f32 / 96.).max(1.);
            }
        }
        self.m.scale = k;
        let img = ui::render(&mut self.m, a.w, a.h);
        POINTER.with(|state| {
            state
                .borrow_mut()
                .update(h, &self.m, self.down || self.m.moving.is_some())
        });
        if !cfg!(test) {
            client_cursor(h, true);
        }
        img.blit(h);
    }
    // The full-screen surface exists only during a user-initiated selection.
    unsafe fn create_surface(&mut self, class: *const u16) -> bool {
        self.drop_surface();
        self.over = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class,
            wide("Sniply Capture").as_ptr(),
            WS_POPUP,
            0,
            0,
            1,
            1,
            null_mut(),
            null_mut(),
            GetModuleHandleW(null_mut()),
            null_mut(),
        );
        if self.over.is_null() {
            return false;
        }
        DwmSetWindowAttribute(self.over, 33, (&1i32 as *const i32).cast(), 4);
        true
    }
    unsafe fn release_mouse(&mut self) {
        let owner = GetCapture();
        if !owner.is_null() && (owner == self.over || owner == self.main) {
            ReleaseCapture();
        }
        self.m.end_gesture(true);
        self.down = false;
        self.m.moving = None;
        if let Some(c) = self.m.cap.as_mut() {
            c.drag.clear();
        }
    }
    unsafe fn drop_surface(&mut self) {
        self.release_mouse();
        let h = std::mem::replace(&mut self.over, null_mut());
        if !h.is_null() {
            ShowWindow(h, SW_HIDE);
            DestroyWindow(h);
            QUEUE.with(|q| q.borrow_mut().retain(|event| event.0 != h));
        }
    }
    unsafe fn back(&mut self) {
        self.drop_surface();
        self.m.cap = None;
        self.m.menu = Menu::Closed;
        self.m.reset();
        self.m.buttons.clear();
        self.m.hovered = None;
        self.m.cursor = (-2, -2);
        self.dirty = true;
    }
    unsafe fn cancel_selection(&mut self) {
        if self.m.cap.is_some() {
            self.back()
        }
    }
    // The frozen desktop already contains the taskbar. Keep the real taskbar
    // behind it only while our selection owns focus, never modify Explorer.
    unsafe fn raise_selection(&self) -> bool {
        !self.over.is_null()
            && self.m.cap.is_some()
            && self.m.recording.is_none()
            && SetWindowPos(
                self.over,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE | SWP_NOOWNERZORDER,
            ) != 0
    }
    unsafe fn show_surface(&mut self, d: R) {
        if !self.create_surface(wide(CLASS).as_ptr()) {
            self.cancel_selection();
            self.m.note(tr!(capture_failed));
            return;
        }
        DwmSetWindowAttribute(
            self.over,
            DWMWA_TRANSITIONS_FORCEDISABLED as u32,
            (&1i32 as *const i32).cast(),
            4,
        );
        if SetWindowPos(
            self.over,
            HWND_TOP,
            d.x,
            d.y,
            d.w,
            d.h,
            SWP_SHOWWINDOW | SWP_NOCOPYBITS,
        ) == 0
        {
            self.cancel_selection();
            self.m.note(tr!(capture_failed));
            return;
        }
        SetForegroundWindow(self.over);
        if GetForegroundWindow() != self.over {
            self.cancel_selection();
            return;
        }
        SetFocus(self.over);
        if GetFocus() != self.over || !self.raise_selection() {
            self.cancel_selection();
        }
    }
    unsafe fn start(&mut self, mode: Mode) {
        if self.m.recording.is_some() {
            return;
        }
        self.dismiss();
        self.release_mouse();
        self.m.commit();
        self.m.mode = mode;
        self.m.menu = Menu::Closed;
        self.m.toast = None;
        if let Some(c) = self.m.cap.as_mut() {
            if c.region.is_none() {
                c.drag.clear();
                return;
            }
            self.back();
        }
        self.m.reset();
        self.down = false;
        let d = desktop();
        let p = pos();
        let mon = monitor(p).offset(-d.x, -d.y);
        let menu = active_menu();
        DwmFlush();
        if mon.w <= 0
            || mon.h <= 0
            || d.w <= 0
            || d.h <= 0
            || i64::from(d.w) * i64::from(d.h) > 100_000_000
        {
            self.back();
            self.m.note(tr!(screen_size));
            return;
        }
        let Some(screen) = Grab::new(d).and_then(|mut g| {
            g.read(false).map(|pixels| Image {
                w: d.w,
                h: d.h,
                pixels: pixels.to_vec(),
            })
        }) else {
            self.back();
            self.m.note(tr!(grab_failed));
            return;
        };
        if self
            .m
            .last
            .as_ref()
            .is_some_and(|s| s.area.intersect(screen.area()) != s.area)
        {
            self.m.last = None;
            if self.m.shape == Shape::Last {
                self.m.shape = Shape::Rect
            }
        }
        self.m.cursor = (p.x - d.x, p.y - d.y);
        let mut cap = Capture::new(screen, d, mon, visible_windows(d));
        capture_displays(&mut cap);
        self.m.cap = Some(cap);
        if let Some(owner) = menu {
            dismiss_captured_menu(owner);
        }
        self.show_surface(d);
    }
    fn clipboard(&mut self, clip: tr::Clip, msg: impl Into<String>) {
        self.next = None;
        self.seq += 1;
        self.pending = Some(Pending(Instant::now(), clip, msg.into()));
        self.retry()
    }
    fn retry(&mut self) {
        if let Some(p) = self.pending.take() {
            #[cfg(test)]
            let published = tr::mock_publish(&p.1);
            #[cfg(not(test))]
            let published = tr::publish(self.main, &p.1);
            if !published && p.0.elapsed() <= Duration::from_secs(2) {
                self.pending = Some(p);
                return;
            }
            let shot = p.1.iter().any(|(id, _)| *id == 17);
            let movie = p.1.iter().any(|(id, _)| *id == 15);
            let kind = if shot {
                // A failed clipboard transfer must still let the user save this shot.
                self.m.last_png =
                    p.1.into_iter()
                        .find(|(_, v)| v.starts_with(b"\x89PNG\r\n\x1a\n"))
                        .map(|(_, v)| v);
                if self.m.last_png.is_some() {
                    Kind::Shot
                } else {
                    Kind::Info
                }
            } else if movie {
                Kind::Movie
            } else {
                Kind::Info
            };
            self.notify(
                kind,
                if published {
                    p.2
                } else if movie {
                    tr!(busy_video).into()
                } else {
                    tr!(busy).into()
                },
            );
            self.dirty = true;
        }
    }
    fn process(&mut self, img: Image, ocr: bool) {
        self.dismiss();
        self.seq += 1;
        let id = self.seq;
        self.pending = None;
        self.m
            .feedback(if ocr { tr!(recognizing) } else { tr!(copying) });
        if self.worker {
            self.next = Some((id, img, ocr));
            return;
        }
        self.dispatch(id, img, ocr)
    }
    fn dispatch(&mut self, id: usize, img: Image, ocr: bool) {
        self.worker = true;
        let tx = self.send.clone();
        let hwnd = self.main as usize;
        thread::spawn(move || {
            let data = if ocr {
                tr::ocr(&img).map(|s| (tr::text(&s), tr!(text_copied).into()))
            } else {
                Ok((tr::image(&img), tr!(shot_copied).into()))
            };
            let _ = tx.send(ResultMsg::Clip(id, data));
            if hwnd != 0 {
                unsafe {
                    PostMessageW(hwnd as HWND, WAKE, 0, 0);
                }
            }
        });
    }
    unsafe fn copy(&mut self) {
        self.m.commit();
        let Some(doc) = self.m.doc() else { return };
        let image = doc.render();
        self.back();
        self.process(image, false);
    }
    unsafe fn pin(&mut self) {
        let Some(doc) = self.m.doc() else { return };
        let desktop = self.m.cap.as_ref().unwrap().desktop;
        let area = doc.selection.area.offset(desktop.x, desktop.y);
        let Some(pin) = crate::pin::Pin::create(doc.render(), area) else {
            self.m.note(tr!(pin_failed));
            return;
        };
        self.back();
        pin.show();
        self.pins.push(pin);
    }
    unsafe fn finish_region(&mut self) {
        let Some(sel) = self.m.candidate(self.m.cursor) else {
            if let Some(cap) = &mut self.m.cap {
                cap.drag.clear()
            }
            return;
        };
        let Some(cap) = self.m.cap.as_mut() else {
            return;
        };
        cap.drag.clear();
        let a = sel.area;
        if a.w < 3
            || a.h < 3
            || a.intersect(cap.screen.area()) != a
            || sel.shape == Shape::Free && sel.points.len() < 3
        {
            self.m.note(tr!(reselect));
            return;
        }
        if self.m.mode == Mode::Video && (a.w < 64 || a.h < 64) {
            self.m.note(tr!(video_min));
            return;
        }
        if self.m.shape == Shape::Last {
            self.m.shape = sel.shape
        }
        self.m.last = Some(sel.clone());
        cap.anchor_region(a);
        cap.region = Some(sel.clone());
        self.m.view = a;
        match self.m.mode {
            Mode::Video => {}
            Mode::Ocr => {
                let image = cap.screen.crop(a);
                self.back();
                self.process(image, true)
            }
            _ => {
                cap.doc = Some(Doc::new(&cap.screen, sel));
                if !self.m.prefs.editing {
                    self.copy()
                }
            }
        }
    }
    unsafe fn record(&mut self) {
        let Some(c) = &self.m.cap else { return };
        let Some(sel) = c.region.clone() else { return };
        let Ok(path) = crate::files::temporary() else {
            self.m.note(tr!(temp_failed));
            return;
        };
        let origin = (c.desktop.x, c.desktop.y);
        let k = self.m.scale;
        let w = (286. * k) as i32;
        let h = (54. * k) as i32;
        let a = c.monitor.offset(origin.0, origin.1);
        self.m.cap = None;
        self.m.menu = Menu::Closed;
        self.m.cursor = (-1, -1);
        if !self.create_surface(wide(CLASS).as_ptr()) {
            self.back();
            self.m.note(tr!(bar_failed));
            return;
        }
        if SetWindowPos(
            self.over,
            HWND_TOPMOST,
            a.x + (a.w - w) / 2,
            a.y + 16,
            w,
            h,
            SWP_SHOWWINDOW,
        ) == 0
        {
            self.back();
            self.m.note(tr!(bar_failed));
            return;
        }
        SetWindowDisplayAffinity(self.over, WDA_EXCLUDEFROMCAPTURE);
        DwmFlush();
        self.m.buttons.clear();
        self.m.recording = Some(Recording::waiting(
            path,
            sel,
            origin,
            self.m.prefs.audio,
            self.m.prefs.delay,
            self.m.prefs.fps,
        ));
        self.begin_video();
    }
    unsafe fn begin_video(&mut self) {
        let Some(rec) = self.m.recording.as_mut() else {
            return;
        };
        let Some(PendingVideo {
            path,
            selection: sel,
            origin,
            sound,
            fps,
            ..
        }) = rec.begin(Instant::now())
        else {
            return;
        };
        self.m.buttons.clear();
        self.dirty = true;
        let flag = rec.control.clone();
        let tx = self.send.clone();
        let hwnd = self.main as usize;
        thread::spawn(move || {
            let res = record(&path, sel, origin, sound, fps, flag, false).map(|_| path);
            let _ = tx.send(ResultMsg::Movie(res));
            PostMessageW(hwnd as HWND, WAKE, 0, 0);
        });
    }
    fn save_prefs(&mut self) {
        if !self.m.prefs.save() {
            self.m.note(tr!(session_only))
        }
    }
    fn listen(&mut self, index: Option<usize>) {
        self.m.menu = Menu::Hotkeys;
        self.m.key_index = index;
        self.m.held_mods = 0;
        self.m.key_error = None;
        self.dirty = true;
    }
    unsafe fn change_key(&mut self, i: usize, key: Chord, reset: bool) {
        self.listen(Some(i));
        let next = match self.m.prefs.changed(i, key, reset, self.m.system_photo) {
            Ok(p) => p,
            Err(e) => {
                self.m.key_error = Some(e);
                return;
            }
        };
        let binding = next.binding(i, self.m.system_photo);
        if (self.m.unavailable[i] || self.m.prefs.binding(i, self.m.system_photo) != binding)
            && !self.bindings.bind(self.main, i, binding)
        {
            self.m.key_error = Some(tr!(key_failed));
            return;
        }
        self.m.prefs = next;
        self.m.unavailable[i] = false;
        self.listen(None);
        self.save_prefs();
    }
    unsafe fn sync_photo(&mut self, system: bool) {
        if self.m.system_photo == system {
            return;
        }
        let old = self.m.prefs.binding(0, self.m.system_photo);
        let new = self.m.prefs.binding(0, system);
        self.m.system_photo = system;
        if old != new {
            self.m.unavailable[0] = !self.bindings.bind(self.main, 0, new);
        }
        self.dirty = true;
    }
    unsafe fn refresh_association(&mut self) {
        if cfg!(test) {
            return;
        }
        self.sync_photo(crate::association::is_default());
        if matches!(self.m.menu, Menu::Settings | Menu::Hotkeys) {
            self.m.capture_handler = crate::screenclip::handler(self.m.system_photo);
        }
    }
    unsafe fn held_modifiers() -> u32 {
        let mut mods = 0;
        for (vk, m) in [
            (VK_CONTROL, MOD_CONTROL),
            (VK_SHIFT, MOD_SHIFT),
            (VK_MENU, MOD_ALT),
            (VK_LWIN, MOD_WIN),
            (VK_RWIN, MOD_WIN),
        ] {
            if GetKeyState(vk as i32) < 0 {
                mods |= m
            }
        }
        mods
    }
    unsafe fn shortcut_input(&mut self, key: u32, mods: u32) {
        let Some(i) = self.m.key_index else {
            if key == 27 {
                self.m.menu = Menu::Settings;
            }
            return;
        };
        match key {
            27 => self.listen(None),
            8 | 46 => self.change_key(i, Chord::OFF, false),
            16..=18 | 91 | 92 => {
                self.m.held_mods = mods;
                self.m.key_error = None;
            }
            k if Chord::accepts(k) => self.change_key(i, Chord(mods, k), false),
            _ => self.m.key_error = Some(tr!(key_range)),
        }
    }
    unsafe fn action(&mut self, cmd: Action) {
        use Action as A;
        self.m.end_gesture(false);
        self.m.commit();
        let prev = self.m.menu;
        self.m.menu = Menu::Closed;
        match cmd {
            A::Start(mode) => self.start(mode),
            A::Switch => {
                if let Some(c) = &mut self.m.cap {
                    if let Some(sel) = &c.region {
                        if self.m.mode == Mode::Video {
                            self.m.mode = Mode::Photo;
                            c.doc
                                .get_or_insert_with(|| Doc::new(&c.screen, sel.clone()));
                        } else if sel.area.w < 64 || sel.area.h < 64 {
                            self.m.note(tr!(video_min))
                        } else {
                            self.m.mode = Mode::Video;
                        }
                    }
                }
            }
            A::Cancel => {
                if self.m.cap.is_some() {
                    self.back()
                }
            }
            A::Pin => self.pin(),
            A::Copy => self.copy(),
            A::Record => self.record(),
            A::Stop
                if self
                    .m
                    .recording
                    .as_ref()
                    .is_some_and(|r| r.pending.is_some()) =>
            {
                self.m.recording = None;
                self.back();
            }
            A::Stop => {
                if let Some(rec) = &mut self.m.recording {
                    rec.stopping = true;
                    rec.control.store(STOP, Ordering::Release)
                }
            }
            A::Pause => {
                if let Some(rec) = &mut self.m.recording {
                    if !rec.stopping && rec.pending.is_none() {
                        if let Some(t) = rec.paused.take() {
                            rec.started += t.elapsed();
                            rec.control.store(RUN, Ordering::Release)
                        } else {
                            rec.paused = Some(Instant::now());
                            rec.control.store(PAUSE, Ordering::Release)
                        }
                    }
                }
            }
            A::Notifications => {
                self.m.prefs.notifications ^= true;
                if !self.m.prefs.notifications {
                    self.dismiss();
                    self.m.toast = None;
                }
                self.m.menu = Menu::Settings;
                self.save_prefs();
            }
            A::Languages => {
                self.m.menu = if prev == Menu::Languages {
                    Menu::Settings
                } else {
                    Menu::Languages
                }
            }
            A::Language(code) => {
                self.m.prefs.language = code;
                crate::i18n::select(code);
                self.dismiss();
                self.m.toast = None;
                self.m.key_error = None;
                self.m.menu = Menu::Settings;
                self.save_prefs();
            }
            A::Autostart => {
                match crate::startup::setting(Some(!self.m.startup)) {
                    Some(on) => self.m.startup = on,
                    None => self.m.note(tr!(startup_failed)),
                }
                self.m.menu = Menu::Settings
            }
            A::Nothing => self.m.menu = prev,
            A::Fps(rate) => {
                self.m.prefs.fps = rate;
                self.save_prefs();
                if prev == Menu::Settings {
                    self.m.menu = prev;
                }
            }
            A::Retention(hours) => {
                self.m.prefs.keep_hours = hours;
                self.save_prefs();
                self.m.menu = Menu::Settings;
            }
            A::Delay(s) => {
                self.m.prefs.delay = s;
                self.save_prefs();
                self.m.menu = Menu::Settings;
            }
            A::Shortcuts if prev == Menu::Hotkeys => self.m.menu = Menu::Settings,
            A::Shortcuts => self.listen(None),
            A::ChooseKey(i) => self.listen((self.m.key_index != Some(i)).then_some(i)),
            A::ClearKey(i) => self.change_key(i, Chord::OFF, false),
            A::DefaultKey(i) => self.change_key(i, DEFAULTS[i], true),
            A::Sound => {
                self.m.prefs.audio.system ^= true;
                self.save_prefs()
            }
            A::Mic => {
                self.m.prefs.audio.mic ^= true;
                self.save_prefs()
            }
            A::EditMode => self.toggle_editing(),
            A::SaveLast => self.save_last(),
            A::Exit => self.done = true,
            A::CaptureDefaults => {
                self.cancel_selection();
                if !cfg!(test) && !crate::association::open_defaults() {
                    self.m.note(tr!(open_defaults_failed));
                }
            }
            A::Select(s) => {
                if s == Shape::Last && self.m.last.is_none() {
                    self.m.note(tr!(no_region))
                } else {
                    self.m.shape = s;
                    if s == Shape::Last && self.m.cap.is_some() {
                        self.finish_region()
                    }
                }
            }
            A::Menu(menu) => {
                if menu == Menu::Settings && prev != Menu::Settings {
                    self.m.startup = crate::startup::setting(None).unwrap_or(false);
                    self.m.menu = menu;
                    self.refresh_association();
                }
                if menu != prev {
                    if let Some((a, _, _)) = self.m.hit() {
                        self.m.menu_at = (a.x, a.end().1 + 9)
                    }
                    self.m.menu = menu
                }
            }
            A::Tool(t) => self.m.choose_tool(t),
            A::Color(rgb) => {
                self.m.set_rgb(rgb);
                self.m.menu = Menu::Palette;
            }
            A::Custom => {
                if prev == Menu::Custom {
                    self.m.menu = Menu::Palette
                } else {
                    self.m.custom = self.m.style().1 | 0xff000000;
                    self.m.hex.clear();
                    self.m.menu = Menu::Custom;
                }
            }
            A::ConfirmColor => {
                if !self.m.hex.is_empty() && self.m.hex.len() != 6 {
                    self.m.menu = Menu::Custom;
                    self.m.note(tr!(bad_hex));
                } else {
                    self.m.set_rgb(self.m.custom);
                    self.m.menu = Menu::Palette;
                }
            }
            A::Slider(kind) => {
                self.m.menu = prev;
                if let Some((area, _, _)) = self.m.hit() {
                    let old = if prev == Menu::Palette {
                        self.m.selected().cloned()
                    } else {
                        None
                    };
                    self.m.gesture = Some(Gesture::Slide(kind, area, old));
                    self.m.adjust(self.m.cursor);
                }
            }
            A::Delete => {
                if let Some(d) = self.m.doc_mut() {
                    d.delete()
                }
            }
            A::Undo => {
                if let Some(d) = self.m.doc_mut() {
                    d.undo()
                }
            }
            A::Redo => {
                if let Some(d) = self.m.doc_mut() {
                    d.redo()
                }
            }
            A::Save => {
                if self.m.doc().is_some() {
                    self.drop_surface();
                    let path = tr::save_as(null_mut(), false);
                    let ok = path
                        .as_ref()
                        .is_some_and(|p| self.m.doc().is_some_and(|d| d.render().png(p)));
                    if ok {
                        self.back();
                        self.m.feedback(tr!(shot_saved));
                    } else if let Some(cap) = self.m.cap.as_ref() {
                        self.show_surface(cap.desktop);
                        if path.is_some() {
                            self.m.note(tr!(png_failed));
                        }
                    }
                }
            }
            A::VideoCopy => {
                if let Some(path) = &self.m.movie {
                    self.clipboard(tr::file(path), tr!(video_copied))
                }
            }
            A::VideoSave => {
                if self.m.cap.is_some() {
                    self.back()
                }
                if let Some(src) = &self.m.movie {
                    if let Some(path) = tr::save_as(null_mut(), true) {
                        if crate::files::reserved(std::path::Path::new(&path)) {
                            self.m.note(tr!(other_name));
                            return;
                        }
                        let ok = std::fs::copy(src, path).is_ok();
                        if ok {
                            self.m.feedback(tr!(video_saved))
                        } else {
                            self.m.note(tr!(save_failed))
                        }
                    }
                }
            }
            A::Folder => {
                if let Some(src) = &self.m.movie {
                    let _ = std::process::Command::new("explorer.exe")
                        .arg(format!("/select,{src}"))
                        .spawn();
                }
            }
        }
        if prev == Menu::Settings && matches!(cmd, A::Mic | A::Sound) {
            self.m.menu = prev
        }
        self.dirty = true
    }

    unsafe fn click(&mut self, button: u32) {
        let p = self.m.cursor;
        if self.m.menu != Menu::Closed
            && !self.m.hit().is_some_and(|(_, a, _)| {
                matches!(
                    a,
                    Action::Select(_)
                        | Action::Color(_)
                        | Action::Slider(_)
                        | Action::Tool(_)
                        | Action::Custom
                        | Action::ConfirmColor
                        | Action::Notifications
                        | Action::Languages
                        | Action::Language(_)
                        | Action::VideoSave
                        | Action::Autostart
                        | Action::CaptureDefaults
                        | Action::EditMode
                        | Action::Shortcuts
                        | Action::ChooseKey(_)
                        | Action::Retention(_)
                        | Action::Delay(_)
                        | Action::Fps(_)
                        | Action::ClearKey(_)
                        | Action::DefaultKey(_)
                        | Action::SaveLast
                        | Action::Exit
                        | Action::Mic
                        | Action::Sound
                        | Action::Nothing
                )
            })
        {
            self.m.menu = Menu::Closed;
            if self.m.hit().is_some() || !self.m.cap.as_ref().is_some_and(|c| c.region.is_none()) {
                return;
            }
        }
        if let Some((rect, a, _)) = self.m.hit() {
            if let Action::Tool(t) = a {
                if t != Tool::Pointer && button == WM_RBUTTONDOWN {
                    self.action(Action::Tool(t));
                    self.m.menu = Menu::Palette;
                    self.m.menu_at = (rect.x, rect.end().1 + 9);
                    return;
                }
            }
            if button != WM_MBUTTONDOWN {
                self.action(a)
            }
            return;
        }
        if self.m.recording.is_some() {
            return;
        }
        self.m.commit();
        if let Some(c) = &mut self.m.cap {
            if self.m.mode == Mode::Pick {
                let px = c.screen.get(p) & 0xffffff;
                let s = if button == WM_RBUTTONDOWN {
                    format!("rgb({}, {}, {})", px >> 16, (px >> 8) & 255, px & 255)
                } else {
                    format!("#{px:06X}")
                };
                self.back();
                self.clipboard(tr::text(&s), tr!(color_copied, s));
                return;
            }
            if button == WM_MBUTTONDOWN && c.region.is_some() {
                self.m.moving = Some(p);

                return;
            }
            if button == WM_RBUTTONDOWN {
                c.region = None;
                c.doc = None;
                c.drag.clear();
                return;
            }
            if c.region.is_none() && button == WM_LBUTTONDOWN {
                c.monitor = c.display_at(p);
                c.drag = vec![p];
                self.down = true;

                return;
            }
        }
        if self.m.doc().is_some() && button == WM_LBUTTONDOWN {
            let at = self.m.point(p);
            let any = self.m.tool == Tool::Pointer || GetKeyState(VK_CONTROL as i32) < 0;
            let tol = 5.0 * self.m.scale;
            let found = self.m.doc().and_then(|d| d.pick(at, tol, any));
            if let Some(d) = self.m.doc_mut() {
                d.selected = found.map(|(i, _)| i);
                if let Some((i, handle)) = found {
                    self.m.gesture = Some(Gesture::Mark(handle, at, d.marks[i].clone()));
                    return;
                }
            }
            if any {
                return;
            }
        }
        if self.m.doc().is_some() && self.m.view.has(p) {
            if button != WM_LBUTTONDOWN {
                return;
            }
            let (tool, color, size) = self.m.style();
            self.m.stroke = Some(Mark {
                tool,
                color,
                size,
                points: vec![self.m.point(p)],
                text: String::new(),
            });
            if self.m.tool == Tool::Text {
                self.m.typing = true
            } else {
                self.down = true;
            }
        }
    }
    unsafe fn mouse(&mut self, msg: u32, l: isize) {
        let p = (l as i16 as i32, (l >> 16) as i16 as i32);
        let old = self.m.hit();
        self.m.cursor = p;
        if self.m.gesture.is_some() {
            if msg == WM_MOUSEMOVE || msg == WM_LBUTTONUP {
                self.m.adjust(p);
            }
            if msg == WM_LBUTTONUP || msg == WM_RBUTTONDOWN {
                self.m.end_gesture(msg == WM_RBUTTONDOWN);
            }
            self.dirty = true;
            return;
        }
        if matches!(msg, WM_LBUTTONDOWN | WM_MBUTTONDOWN | WM_RBUTTONDOWN) {
            self.click(msg);
            self.dirty = true;
            return;
        }
        if let Some(a) = self.m.moving {
            if let Some(c) = &mut self.m.cap {
                if let Some(s) = &mut c.region {
                    let b = s.area;
                    let dx = (p.0 - a.0).clamp(-b.x, c.screen.w - b.x - b.w);
                    let dy = (p.1 - a.1).clamp(-b.y, c.screen.h - b.y - b.h);
                    s.area = b.offset(dx, dy);
                    for q in &mut s.points {
                        q.0 += dx;
                        q.1 += dy
                    }
                    if let Some(doc) = &mut c.doc {
                        doc.selection = s.clone();
                        doc.base = c.screen.crop(s.area);
                    }
                    self.m.last = Some(s.clone());
                    if msg == WM_MBUTTONUP {
                        c.anchor_region(b.offset(dx, dy));
                    }
                }
            }
            self.m.moving = Some(p);
            self.dirty = true;
            if msg == WM_MBUTTONUP {
                self.m.moving = None;
            }
            return;
        }
        if self.down {
            let q = self.m.point(p);
            if let Some(st) = self.m.stroke.as_mut() {
                if st.points.last() != Some(&q) {
                    if st.points.len() > 1 && !matches!(st.tool, Tool::Pen | Tool::Marker) {
                        st.points.pop();
                    }
                    st.points.push(q)
                }
            } else if let Some(cap) = self.m.cap.as_mut() {
                let q = cap.screen.area().inside(p);
                self.m.cursor = q;
                if self.m.shape == Shape::Free {
                    cap.drag.push(q)
                }
            }
            if msg == WM_LBUTTONUP {
                self.down = false;
                if self.m.stroke.is_some() {
                    self.m.commit()
                } else {
                    self.finish_region()
                }
            }
            self.dirty = true;
            return;
        }
        if msg == WM_MOUSEMOVE {
            let new = self.m.hit();
            if old != new {
                self.m.hovered = new.map(|_| Instant::now());
                self.tip = false;
                self.dirty = true
            }

            if self.m.cap.as_ref().is_some_and(|c| c.region.is_none())
                && (self.m.mode == Mode::Pick
                    || matches!(self.m.shape, Shape::Window | Shape::Monitor))
            {
                self.dirty = true;
            }
        }
    }
    unsafe fn key(&mut self, key: u32) {
        use Action as A;
        let ctrl = GetKeyState(17) < 0;
        let esc = key == 27;
        if self.m.gesture.is_some() {
            if esc {
                self.release_mouse()
            }
            return;
        }
        if self.m.menu == Menu::Custom {
            match key {
                27 => self.action(A::Custom),
                13 => self.action(A::ConfirmColor),
                8 => {
                    self.m.hex.pop();
                }
                _ => {}
            }
            return;
        }
        if self.m.menu == Menu::Languages {
            if esc {
                self.m.menu = Menu::Settings
            }
            return;
        }
        if self.m.menu == Menu::Hotkeys {
            self.shortcut_input(key, Self::held_modifiers());
            return;
        }
        if self.m.recording.is_some() {
            if esc {
                self.action(A::Stop)
            } else if key == 32 {
                self.action(A::Pause)
            }
            return;
        }
        if self.m.typing {
            if esc {
                self.m.stroke = None;
                self.m.typing = false
            } else if key == 13 {
                self.m.commit()
            }
            return;
        }
        if esc {
            if self.m.menu != Menu::Closed {
                self.m.menu = Menu::Closed
            } else if self.m.selected().is_some() {
                if let Some(d) = self.m.doc_mut() {
                    d.selected = None
                }
            } else if self.m.cap.is_some() {
                self.back()
            } else {
                self.m.movie = None
            }
            return;
        }
        if ctrl {
            match key {
                78 => self.action(A::Start(Mode::Photo)),
                67 => self.action(A::Copy),
                83 => self.action(A::Save),
                90 => self.action(A::Undo),
                89 => self.action(A::Redo),
                _ => {}
            }
            return;
        }
        if key == 86 && self.m.cap.is_some() {
            self.action(A::Switch);
            return;
        }
        if key == 13 && self.m.cap.is_some() {
            if self.m.mode == Mode::Video {
                self.action(A::Record)
            } else {
                self.action(A::Copy)
            }
            return;
        }
        if self.m.doc().is_some() {
            match key {
                77 => self.action(A::Tool(Tool::Pointer)),
                46 => self.action(A::Delete),
                80 => self.action(A::Tool(Tool::Pen)),
                65 => self.action(A::Tool(Tool::Arrow)),
                72 => self.action(A::Tool(Tool::Marker)),
                82 => self.action(A::Tool(Tool::Box)),
                79 => self.action(A::Tool(Tool::Oval)),
                66 => self.action(A::Tool(Tool::Cover)),
                84 => self.action(A::Tool(Tool::Text)),
                _ => {}
            }
        }
    }
    unsafe fn tick(&mut self) {
        #[cfg(not(test))]
        if self.m.cap.is_some()
            && (GetForegroundWindow() != self.over || IsWindowVisible(self.over) == 0)
        {
            self.cancel_selection()
        }
        if self
            .notice
            .as_ref()
            .is_some_and(|n| Instant::now() >= n.until)
        {
            self.dismiss()
        }
        self.retry();
        if self
            .m
            .toast
            .as_ref()
            .is_some_and(|(_, t)| t.elapsed().as_secs() >= 3)
        {
            self.m.toast = None;
            self.dirty = true;
        }
        if !self.tip
            && self
                .m
                .hovered
                .is_some_and(|t| t.elapsed().as_millis() > 480)
        {
            self.tip = true;
            self.dirty = true;
        }
        if self
            .m
            .recording
            .as_ref()
            .is_some_and(|rec| rec.pending.is_some())
        {
            self.begin_video();
            self.dirty = true;
        }
        if self.m.recording.is_some() && self.last_tick.elapsed().as_millis() > 240 {
            self.last_tick = Instant::now();
            self.dirty = true
        }
        while let Ok(data) = self.recv.try_recv() {
            self.handle_result(data);
        }
    }
    unsafe fn handle_result(&mut self, data: ResultMsg) {
        match data {
            ResultMsg::Movie(res) => {
                self.m.recording = None;
                self.back();
                match res {
                    Ok(path) => {
                        self.m.movie = Some(path);
                        self.action(Action::VideoCopy)
                    }
                    Err(e) => self.m.note(e),
                }
            }
            ResultMsg::Clip(n, res) => {
                self.worker = false;
                if let Some((id, img, ocr)) = self.next.take() {
                    self.dispatch(id, img, ocr)
                }
                if n != self.seq {
                    return;
                }
                match res {
                    Ok((clip, msg)) => self.clipboard(clip, msg),
                    Err(e) => self.m.note(e),
                }
            }
        }
        self.dirty = true
    }
    unsafe fn event(&mut self, (h, msg, w, l): Event) {
        if let Some(index) = self.pins.iter().position(|pin| pin.hwnd == h) {
            use crate::pin::Command;
            match self.pins[index].event(msg, w, l) {
                Command::Close => {
                    self.pins.swap_remove(index);
                }
                Command::Copy => self.process(self.pins[index].image.clone(), false),
                Command::Save => {
                    if let Some(path) = tr::save_as(h, false) {
                        let ok = self.pins[index].image.png(&path);
                        self.notify(
                            Kind::Info,
                            if ok { tr!(shot_saved) } else { tr!(png_failed) },
                        );
                    }
                }
                Command::None => {}
            }
            return;
        }
        if !self.panel.is_null() && h == self.panel {
            self.notice_event(msg, l);
            return;
        }
        if msg == WM_TIMER && w == CACHE_TIMER && h == self.main {
            if self.m.recording.is_none() {
                crate::files::schedule(self.m.prefs.keep_hours, self.m.movie.clone());
            }
            return;
        }
        if msg == WM_TIMER || msg == WAKE {
            self.tick();
            return;
        }
        if msg == WM_ACTIVATEAPP || msg == WM_KILLFOCUS || msg == WM_CANCELMODE {
            if h != self.win() {
                return;
            }
            if msg == WM_CANCELMODE
                || GetForegroundWindow() != h
                || (msg == WM_KILLFOCUS && GetFocus() != h)
            {
                self.release_mouse();
                if self.m.cap.is_some() {
                    self.cancel_selection()
                } else if !self.m.typing {
                    self.m.stroke = None;
                    self.dirty = true;
                }
            }
            return;
        }
        if h == self.main && matches!(msg, ASSOCIATIONS | WM_SETTINGCHANGE) {
            self.refresh_association();
            return;
        }
        if msg == SCREENCLIP {
            if h == self.main {
                self.refresh_association();
                if self.m.menu == Menu::Hotkeys
                    && self.m.key_index.is_some()
                    && w == crate::screenclip::PHOTO
                {
                    self.m.key_error = Some(tr!(reserved));
                    self.dirty = true;
                }
            }
            // External launch requests must never stop a recording or discard edits.
            if h == self.main && self.m.recording.is_none() && self.m.cap.is_none() {
                if let Some(mode) = crate::screenclip::mode(w) {
                    self.action(Action::Start(mode));
                }
            }
            return;
        }
        if msg == WM_HOTKEY || msg == AGAIN {
            let w = if msg == WM_HOTKEY {
                if !(1..=8).contains(&w) {
                    return;
                }
                let i = (w - 1) % 4;
                if !cfg!(test) && self.bindings.ids[i] as usize != w {
                    return;
                }
                if self.m.menu == Menu::Hotkeys {
                    if let Some(target) = self.m.key_index {
                        self.change_key(target, self.m.prefs.keys[i], false);
                    }
                    return;
                }
                i + 1
            } else {
                w
            };
            if self.m.cap.is_some() && (w == 1 || msg == AGAIN) {
                self.cancel_selection();
                return;
            }
            if self.m.recording.is_some() {
                if w == 2 {
                    self.action(Action::Stop)
                }
                return;
            }
            self.action(Action::Start(match w {
                2 => Mode::Video,
                3 => Mode::Pick,
                4 => Mode::Ocr,
                _ => Mode::Photo,
            }));
            return;
        }
        if h != self.win() {
            if msg == WM_CLOSE && h == self.main && self.m.recording.is_some() {
                self.action(Action::Stop)
            }
            return;
        }
        match msg {
            WM_CLOSE => {
                if self.m.recording.is_some() {
                    self.action(Action::Stop)
                } else if self.m.cap.is_some() {
                    self.back()
                } else {
                    self.done = true;
                }
            }
            WM_PAINT | WM_SIZE => self.dirty = true,
            WM_DISPLAYCHANGE if self.m.cap.is_some() => self.back(),
            WM_CAPTURECHANGED => {
                self.m.end_gesture(true);
                self.down = false;
                self.m.moving = None;
                if !self.m.typing {
                    self.m.stroke = None
                }
                if let Some(c) = &mut self.m.cap {
                    c.drag.clear()
                }
            }
            WM_KEYDOWN => {
                self.key(w as u32);
                self.dirty = true;
            }
            WM_CHAR if self.m.menu == Menu::Custom => {
                if let Some(ch) = char::from_u32(w as u32).filter(|c| c.is_ascii_hexdigit()) {
                    if self.m.hex.len() == 6 {
                        self.m.hex.clear();
                    }
                    self.m.hex.push(ch.to_ascii_uppercase());
                    if self.m.hex.len() == 6 {
                        if let Ok(rgb) = u32::from_str_radix(&self.m.hex, 16) {
                            self.m.custom = 0xff000000 | rgb
                        }
                    }
                    self.dirty = true;
                }
            }
            WM_CHAR if self.m.typing => {
                if let Some(s) = self.m.stroke.as_mut() {
                    if w == 8 {
                        s.text.pop();
                    } else if let Some(ch) = char::from_u32(w as u32) {
                        if !ch.is_control() && s.text.len() < 1024 {
                            s.text.push(ch)
                        }
                    }
                    self.dirty = true
                }
            }
            WM_MOUSEWHEEL if self.m.gesture.is_some() || self.m.menu != Menu::Closed => {}
            WM_MOUSEWHEEL => {
                let z = ((w >> 16) as i16).signum() as i32;
                if self.m.cap.is_some() && self.m.shape == Shape::Round {
                    self.m.radius = (self.m.radius + z * 4).clamp(0, 512);
                    if let Some(c) = &mut self.m.cap {
                        if let Some(s) = &mut c.region {
                            s.radius = self.m.radius
                        }
                        if let Some(d) = &mut c.doc {
                            d.selection.radius = self.m.radius
                        }
                    }
                    self.dirty = true
                }
            }
            WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_MBUTTONUP | WM_LBUTTONUP
            | WM_MOUSEMOVE => self.mouse(msg, l),
            _ => {}
        }
    }
}
unsafe fn forward_request(h: HWND, request: usize) -> bool {
    let mut pid = 0;
    if GetWindowThreadProcessId(h, &mut pid) == 0 {
        return false;
    }
    // The short-lived process launched by Windows can grant the resident
    // process foreground rights before it shows the capture surface.
    if !cfg!(test) && pid != std::process::id() {
        AllowSetForegroundWindow(pid);
    }
    PostMessageW(h, if request == 0 { AGAIN } else { SCREENCLIP }, request, 0) != 0
}

unsafe fn forward_to_running(class: &[u16], title: &[u16], request: usize) -> bool {
    let version = wide(VERSION_PROP);
    // A simultaneous cold start may still be creating its hidden window.
    (0..=40).any(|attempt| {
        if attempt != 0 {
            thread::sleep(Duration::from_millis(15));
        }
        let h = FindWindowW(class.as_ptr(), title.as_ptr());
        !h.is_null() && !GetPropW(h, version.as_ptr()).is_null() && forward_request(h, request)
    })
}

pub unsafe fn run(request: usize) {
    SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    crate::i18n::select(crate::i18n::AUTO);
    let class = wide(CLASS);
    let title = wide("Sniply");
    let name = wide("Local\\Sniply.010.Single");
    let mutex = CreateMutexW(null_mut(), 0, name.as_ptr());
    if !mutex.is_null() && GetLastError() == ERROR_ALREADY_EXISTS {
        if !forward_to_running(&class, &title, request) {
            MessageBoxW(
                null_mut(),
                wide(tr!(another_version)).as_ptr(),
                title.as_ptr(),
                MB_OK | MB_ICONINFORMATION,
            );
        }
        CloseHandle(mutex);
        return;
    }
    crate::draw::start();
    let module = GetModuleHandleW(null_mut());
    let wc = WNDCLASSW {
        lpfnWndProc: Some(proc),
        hInstance: module,
        lpszClassName: class.as_ptr(),
        hIcon: LoadIconW(module, 1usize as _),
        hCursor: LoadCursorW(null_mut(), IDC_ARROW),
        ..Default::default()
    };
    RegisterClassW(&wc);
    // Invisible owner for hotkeys, timers, clipboard and single-instance wakeups.
    let main = CreateWindowExW(
        WS_EX_TOOLWINDOW,
        class.as_ptr(),
        title.as_ptr(),
        WS_POPUP,
        0,
        0,
        0,
        0,
        null_mut(),
        null_mut(),
        module,
        null_mut(),
    );
    let panel = CreateWindowExW(
        WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
        class.as_ptr(),
        wide("Sniply Notification").as_ptr(),
        WS_POPUP,
        0,
        0,
        1,
        1,
        null_mut(),
        null_mut(),
        module,
        null_mut(),
    );
    if main.is_null() || panel.is_null() {
        return;
    }
    SetPropW(main, wide(VERSION_PROP).as_ptr(), main);
    DwmSetWindowAttribute(panel, 33, (&2i32 as *const i32).cast(), 4);

    let (send, recv) = channel();
    let mut app = App::new(main, null_mut(), send, recv);
    app.panel = panel;
    app.m.prefs = Preferences::load();
    crate::i18n::select(app.m.prefs.language);
    use windows_sys::Win32::UI::Shell::*;
    // No idle polling. The shell reports default-app changes to the hidden owner.
    let entry = SHChangeNotifyEntry {
        pidl: null_mut(),
        fRecursive: 1,
    };
    let subscription = SHChangeNotifyRegister(
        main,
        SHCNRF_ShellLevel,
        SHCNE_ASSOCCHANGED as i32,
        ASSOCIATIONS,
        1,
        &entry,
    );
    app.m.system_photo = crate::association::is_default();
    for i in 0..4 {
        app.m.unavailable[i] =
            !app.bindings
                .bind(main, i, app.m.prefs.binding(i, app.m.system_photo));
    }
    let primary = app.m.prefs.primary(app.m.system_photo);
    let panel_key = primary.label();
    let launch = if primary == Chord::OFF {
        tr!(reopen).into()
    } else if app.m.unavailable[0] && !app.m.system_photo {
        tr!(key_busy).into()
    } else if app.m.unavailable.contains(&true) {
        tr!(conflicting_key, panel_key)
    } else {
        tr!(launch, panel_key)
    };
    if request == 0 {
        app.notify(Kind::Info, launch);
    } else {
        PostMessageW(main, SCREENCLIP, request, 0);
    }
    crate::files::schedule(app.m.prefs.keep_hours, None);
    SetTimer(main, CACHE_TIMER, 60 * 60 * 1000, None);
    SetTimer(main, 1, 65, None);
    let mut timer = true;
    let mut msg = MSG::default();
    while !app.done && GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
        // Capture Alt/F10 and modifier releases only in the focused field.
        // Do not turn recorded keys into menu accelerators or text input.
        if msg.hwnd == app.over
            && app.m.menu == Menu::Hotkeys
            && app.m.key_index.is_some()
            && matches!(
                msg.message,
                WM_KEYDOWN | WM_SYSKEYDOWN | WM_KEYUP | WM_SYSKEYUP
            )
        {
            if matches!(msg.message, WM_KEYDOWN | WM_SYSKEYDOWN) && msg.lParam & (1 << 30) == 0 {
                app.shortcut_input(msg.wParam as u32, App::held_modifiers());
            } else if app.m.key_index.is_some() {
                app.m.held_mods = App::held_modifiers();
            }
            app.dirty = true;
        } else {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        while let Some(e) = QUEUE.with(|q| q.borrow_mut().pop_front()) {
            app.event(e);
            if app.done {
                break;
            }
        }
        if app.m.cap.is_none() && app.m.recording.is_none() {
            if let Some((text, _)) = app.m.toast.take() {
                if !text.ends_with('…') {
                    app.notify(Kind::Info, text)
                }
            }
        }
        if app.dirty && !app.done {
            app.dirty = false;
            app.paint()
        }
        // Sleep on the message queue while idle. Worker threads post WAKE on completion.
        let need_timer = app.m.cap.is_some()
            || app.notice.is_some()
            || app.pending.is_some()
            || app.m.toast.is_some()
            || app.m.recording.is_some()
            || (!app.tip && app.m.hovered.is_some());
        if need_timer != timer {
            if need_timer {
                SetTimer(main, 1, 65, None);
            } else {
                KillTimer(main, 1);
            }
            timer = need_timer;
        }
    }
    if subscription != 0 {
        SHChangeNotifyDeregister(subscription);
    }
    app.bindings.release(main);
    KillTimer(main, CACHE_TIMER);
    KillTimer(main, 1);
    app.pins.clear();
    DestroyWindow(panel);
    RemovePropW(main, wide(VERSION_PROP).as_ptr());
    app.drop_surface();
    DestroyWindow(main);
    if !mutex.is_null() {
        CloseHandle(mutex);
    }
}

#[test]
fn menu_detection_requires_native_menu_and_owner() {
    let owner = std::ptr::dangling_mut();
    let mut info = GUITHREADINFO {
        hwndActive: owner,
        hwndCapture: owner,
        ..Default::default()
    };
    for flags in [
        GUI_INMENUMODE,
        GUI_POPUPMENUMODE,
        GUI_INMENUMODE | GUI_POPUPMENUMODE,
        GUI_SYSTEMMENUMODE,
    ] {
        info.flags = flags;
        info.hwndMenuOwner = null_mut();
        assert_eq!(menu_owner(&info), None);
        info.hwndMenuOwner = owner;
        assert_eq!(menu_owner(&info), Some(owner));
    }
    // Ordinary mouse capture and moving a window are not popup menus.
    for flags in [0, GUI_INMOVESIZE, GUI_CARETBLINKING] {
        info.flags = flags;
        assert_eq!(menu_owner(&info), None);
    }
}

#[cfg(test)]
#[test]
fn screenclip_across_processes() {
    // This test uses its own window class, never the user's live Sniply.
    const TARGET: &str = "SNIPLY_TEST_RECEIVER_PID";
    let name = |pid: u32| wide(&format!("Sniply.Test.Protocol.{pid}"));
    unsafe {
        if let Ok(pid) = std::env::var(TARGET) {
            let class = name(pid.parse().unwrap());
            for uri in [
                "ms-screenclip://?source=HotKey",
                "ms-screenclip://capture/video",
                "ms-screenclip:///?type=textExtractor",
            ] {
                let id =
                    crate::screenclip::request(["--screenclip".into(), uri.into()].into_iter())
                        .unwrap();
                assert!(forward_to_running(&class, &class, id));
            }
            return;
        }
        let class = name(std::process::id());
        let module = GetModuleHandleW(null_mut());
        let wc = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: module,
            lpszClassName: class.as_ptr(),
            ..Default::default()
        };
        assert_ne!(RegisterClassW(&wc), 0);
        let main = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class.as_ptr(),
            class.as_ptr(),
            WS_POPUP,
            0,
            0,
            0,
            0,
            null_mut(),
            null_mut(),
            module,
            null_mut(),
        );
        assert!(!main.is_null());
        assert_ne!(SetPropW(main, wide(VERSION_PROP).as_ptr(), main), 0);
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "os::screenclip_across_processes"])
            .env(TARGET, std::process::id().to_string())
            .output()
            .unwrap();
        assert!(
            result.status.success(),
            "{}",
            String::from_utf8_lossy(&result.stdout)
        );
        let mut msg = MSG::default();
        for id in [
            crate::screenclip::PHOTO,
            crate::screenclip::VIDEO,
            crate::screenclip::TEXT,
        ] {
            assert_ne!(
                PeekMessageW(&mut msg, main, SCREENCLIP, SCREENCLIP, PM_REMOVE),
                0
            );
            assert_eq!(msg.wParam, id);
        }
        assert_eq!(
            PeekMessageW(&mut msg, main, SCREENCLIP, SCREENCLIP, PM_REMOVE),
            0
        );
        RemovePropW(main, wide(VERSION_PROP).as_ptr());
        DestroyWindow(main);
        UnregisterClassW(class.as_ptr(), module);
    }
}
#[test]
fn repeat_inline_capture_and_pin() {
    unsafe {
        crate::draw::start();
        let class = wide("Sniply.Hidden.Test");
        let module = GetModuleHandleW(null_mut());
        let wc = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: module,
            lpszClassName: class.as_ptr(),
            ..Default::default()
        };
        assert_ne!(RegisterClassW(&wc), 0);
        let hidden = || {
            CreateWindowExW(
                WS_EX_TOOLWINDOW,
                class.as_ptr(),
                class.as_ptr(),
                WS_POPUP,
                0,
                0,
                860,
                540,
                null_mut(),
                null_mut(),
                module,
                null_mut(),
            )
        };
        let main = hidden();
        let over = null_mut();
        assert!(!main.is_null());
        let (send, recv) = channel();
        let mut app = App::new(main, over, send, recv);
        let a = r(0, 0, 860, 540);
        for i in 0..=100 {
            assert!(app.create_surface(class.as_ptr()));
            let over = app.over;
            app.m.cap = Some(Capture::new(
                Image::new(a.w, a.h, 0xff6497cf + i),
                a,
                a,
                vec![],
            ));
            app.m.shape = if i % 2 == 0 {
                Shape::Circle
            } else {
                Shape::Rect
            };
            app.m.buttons.clear();
            app.mouse(WM_LBUTTONDOWN, 100 | (120 << 16));
            app.mouse(WM_LBUTTONUP, 380 | (320 << 16));
            assert!(app.m.doc().is_some());
            let _ = ui::render(&mut app.m, a.w, a.h);
            app.mouse(WM_LBUTTONDOWN, 150 | (167 << 16));
            app.mouse(WM_MOUSEMOVE, 180 | (177 << 16));
            app.mouse(WM_LBUTTONUP, 217 | (213 << 16));
            assert_eq!(app.m.doc().unwrap().marks.len(), 1);
            if i == 0 {
                app.key(69);
                assert!(app.m.doc().is_some() && app.pins.is_empty());
                app.action(Action::Switch);
                assert!(app.m.doc().is_none());
                app.action(Action::Switch);
                let image = app.m.doc().unwrap().render();
                assert_eq!(app.m.doc().unwrap().marks.len(), 1);
                let a = app.m.buttons.iter().find(|b| b.1 == Action::Pin).unwrap().0;
                app.m.cursor = (a.x + 12, a.y + 12);
                app.click(WM_LBUTTONDOWN);
                assert_eq!(app.pins.len(), 1);
                assert_eq!(app.pins[0].image.pixels, image.pixels);
            } else {
                app.action(Action::Copy);
                let t = Instant::now();
                while app.worker || app.pending.is_some() {
                    app.tick();
                    assert!(t.elapsed().as_secs() < 8);
                    std::thread::sleep(Duration::from_millis(1));
                }
                assert_eq!(tr::COPIES.get(), i as usize);
            }
            assert!(app.m.cap.is_none());
            assert_eq!(app.pins.len(), 1);
            assert!(app.next.is_none());
            assert_eq!(IsWindowVisible(main), 0);
            assert_eq!(IsWindow(over), 0);
            assert!(app.over.is_null());
        }
        // Verify the pencil button works even with Settings open.
        let pin = app.pins[0].hwnd;
        assert_eq!(IsWindowVisible(pin), 0);
        app.event((pin, WM_KEYDOWN, 27, 0));
        assert!(app.pins.is_empty() && !app.done);
        assert_eq!(IsWindow(pin), 0);
        app.dismiss();
        app.m.shape = Shape::Rect;
        app.m.cap = Some(Capture::new(Image::new(a.w, a.h, 0xff55aa33), a, a, vec![]));
        let _ = ui::render(&mut app.m, a.w, a.h);
        let shape = app
            .m
            .buttons
            .iter()
            .find(|b| b.1 == Action::Menu(Menu::Shapes))
            .unwrap()
            .0;
        assert_eq!((shape.w, shape.h), (34, 34));
        let mut toolbar: Vec<_> = app
            .m
            .buttons
            .iter()
            .filter(|(r, action, _)| r.y == shape.y && *action != Action::Nothing)
            .collect();
        toolbar.sort_by_key(|item| item.0.x);
        assert!(toolbar[2].1 == Action::EditMode);
        assert!(toolbar[3].1 == Action::Menu(Menu::Shapes));
        app.m.cursor = (shape.x + 20, shape.y + 20);
        app.click(WM_LBUTTONDOWN);
        let _ = ui::render(&mut app.m, a.w, a.h);
        assert!(app.m.menu == Menu::Shapes);
        for (s, _, _) in shapes() {
            assert!(app.m.buttons.iter().any(|b| b.1 == Action::Select(s)))
        }
        let circle = app
            .m
            .buttons
            .iter()
            .find(|b| b.1 == Action::Select(Shape::Circle))
            .unwrap()
            .0;
        app.m.cursor = (circle.x + 30, circle.y + 18);
        app.click(WM_LBUTTONDOWN);
        assert!(app.m.menu == Menu::Closed && app.m.shape == Shape::Circle);
        let _ = ui::render(&mut app.m, a.w, a.h);
        assert!(app
            .m
            .buttons
            .iter()
            .any(|b| b.0 == shape && b.2 == tr!(circle)));
        app.m.shape = Shape::Rect;
        let gear = app
            .m
            .buttons
            .iter()
            .find(|item| item.1 == Action::Menu(Menu::Settings))
            .unwrap()
            .0;
        app.m.cursor = (gear.x + 10, gear.y + 10);
        app.click(WM_LBUTTONDOWN);
        let _ = ui::render(&mut app.m, a.w, a.h);
        assert!(app.m.menu == Menu::Settings);
        assert_eq!(
            app.m
                .buttons
                .iter()
                .filter(|b| b.1 == Action::EditMode)
                .count(),
            1
        );
        let toggle = app
            .m
            .buttons
            .iter()
            .rev()
            .find(|item| item.1 == Action::EditMode)
            .unwrap()
            .0;
        assert_eq!(toggle.y, gear.y);
        assert_eq!((toggle.w, toggle.h), (gear.w, gear.h));
        app.m.cursor = (toggle.x + toggle.w / 2, toggle.y + toggle.h / 2);
        app.click(WM_LBUTTONDOWN);
        assert!(!app.m.prefs.editing && app.m.menu == Menu::Closed);
        app.mouse(WM_LBUTTONDOWN, 30 | (165 << 16));
        app.mouse(WM_LBUTTONUP, 165 | (285 << 16));
        assert!(app.m.cap.is_none() && app.pins.is_empty());
        let wait = |app: &mut App| {
            let t = Instant::now();
            while app.worker || app.pending.is_some() {
                app.tick();
                assert!(t.elapsed().as_secs() < 5);
                thread::sleep(Duration::from_millis(1));
            }
        };
        wait(&mut app);
        assert_eq!(
            app.notice.as_ref().unwrap().hit((48, 68)),
            Some(Click::Save)
        );
        let first = app.m.last_png.clone().unwrap();
        assert!(first.ends_with(b"IEND\xaeB\x60\x82"));
        app.notice.as_mut().unwrap().until = Instant::now();
        app.tick();
        assert!(app.notice.is_none());
        assert_eq!(app.m.last_png.as_ref().unwrap(), &first);
        for col in [0xff112233, 0xff224466, 0xff336699] {
            app.m.cap = Some(Capture::new(Image::new(a.w, a.h, col), a, a, vec![]));
            app.mouse(WM_LBUTTONDOWN, 30 | (165 << 16));
            app.mouse(WM_LBUTTONUP, 165 | (285 << 16));
        }
        wait(&mut app);
        assert_ne!(app.m.last_png.as_ref().unwrap(), &first);
        let expected = Image::new(135, 120, 0xff336699);
        assert_eq!(app.m.last_png, expected.encoded());
        assert_eq!(
            app.notice.as_ref().unwrap().hit((200, 68)),
            Some(Click::Save)
        );
        app.notice_event(WM_LBUTTONUP, 295 | (18 << 16));
        assert!(app.notice.is_none() && app.pins.is_empty() && !app.done);
        app.action(Action::Exit);
        assert!(app.done);
        app.drop_surface();
        DestroyWindow(main);
        UnregisterClassW(class.as_ptr(), module);
    }
}
#[test]
fn cancel_during_drag() {
    use windows_sys::Win32::System::Threading::{
        GetCurrentProcess, GetGuiResources, GR_GDIOBJECTS, GR_USEROBJECTS,
    };
    unsafe {
        crate::draw::start();
        let class = wide("Sniply.Test.Cancel");
        let module = GetModuleHandleW(null_mut());
        let wc = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: module,
            lpszClassName: class.as_ptr(),
            ..Default::default()
        };
        assert_ne!(RegisterClassW(&wc), 0);
        let main = CreateWindowExW(
            WS_EX_TOOLWINDOW,
            class.as_ptr(),
            class.as_ptr(),
            WS_POPUP,
            0,
            0,
            100,
            100,
            null_mut(),
            null_mut(),
            module,
            null_mut(),
        );
        assert!(!main.is_null());
        let (send, recv) = channel();
        let mut app = App::new(main, null_mut(), send, recv);
        let count = || {
            (
                GetGuiResources(GetCurrentProcess(), GR_GDIOBJECTS),
                GetGuiResources(GetCurrentProcess(), GR_USEROBJECTS),
            )
        };
        let mut before = (0, 0);
        let area = r(0, 0, 800, 540);
        for i in 0..310 {
            if i == 10 {
                before = count();
            }
            assert!(app.create_surface(class.as_ptr()));
            let h = app.over;
            assert_eq!(GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST, 0);
            assert_eq!(IsWindowVisible(h), 0);
            app.m.cap = Some(Capture::new(
                Image::new(area.w, area.h, 0xff556677),
                area,
                area,
                vec![],
            ));
            assert!(app.raise_selection());
            assert_ne!(GetWindowLongW(h, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST, 0);
            assert_eq!(GetWindowLongW(main, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST, 0);
            assert_eq!(IsWindowVisible(h), 0);
            app.mouse(WM_LBUTTONDOWN, 10 | (120 << 16));
            app.mouse(WM_MOUSEMOVE, 200 | (320 << 16));
            assert!(app.down);
            assert!(GetCapture().is_null());
            let _ = ui::render(&mut app.m, area.w, area.h);
            match i % 6 {
                0 => app.event((h, WM_ACTIVATEAPP, 0, 0)),
                1 => app.event((h, WM_CANCELMODE, 0, 0)),
                2 => app.event((h, WM_KILLFOCUS, 0, 0)),
                3 => app.event((h, WM_KEYDOWN, 27, 0)),
                4 => app.event((main, WM_HOTKEY, 1, 0)),
                _ => app.event((h, WM_DISPLAYCHANGE, 0, 0)),
            }
            assert!(app.m.cap.is_none() && !app.down && app.over.is_null());
            assert!(GetCapture().is_null());
            assert_eq!(IsWindow(h), 0);
        }
        let after = count();
        println!("300 cancelled selections: GDI / USER {before:?} -> {after:?}");
        assert!(
            after.0 <= before.0 + 10 && after.1 <= before.1 + 10,
            "GUI resource growth"
        );
        DestroyWindow(main);
        UnregisterClassW(class.as_ptr(), module);
    }
}
#[test]
fn cancel_countdown() {
    unsafe {
        let (send, recv) = channel();
        let mut app = App::new(null_mut(), null_mut(), send, recv);
        for case in 0..4 {
            app.m.recording = Some(Recording::waiting(
                String::new(),
                Selection::default(),
                (0, 0),
                crate::keys::Audio::default(),
                5,
                60,
            ));
            app.action(Action::Pause);
            assert!(app.m.recording.as_ref().unwrap().paused.is_none());
            app.event((app.main, SCREENCLIP, crate::screenclip::VIDEO, 0));
            assert!(app.m.recording.is_some());
            match case {
                0 => app.key(27),
                1 => app.event((app.main, WM_HOTKEY, 2, 0)),
                2 => app.event((app.main, WM_CLOSE, 0, 0)),
                _ => app.action(Action::Stop),
            }
            assert!(app.m.recording.is_none());
            assert!(app.m.movie.is_none());
        }
    }
}
#[test]
fn defaults_row_opens_from_settings_and_releases_overlay() {
    unsafe {
        crate::draw::start();
        let (send, recv) = channel();
        let mut app = App::new(null_mut(), null_mut(), send, recv);
        let a = r(0, 0, 860, 580);
        app.m.cap = Some(Capture::new(Image::new(a.w, a.h, 0xff6497cf), a, a, vec![]));
        app.m.menu = Menu::Settings;
        app.event((app.main, SCREENCLIP, crate::screenclip::VIDEO, 0));
        assert!(app.m.cap.is_some() && app.m.menu == Menu::Settings);
        let _ = ui::render(&mut app.m, a.w, a.h);
        assert!(!app.m.buttons.iter().any(|b| b.1 == Action::CaptureDefaults));
        app.m.capture_handler = Some("Sniply".into());
        let _ = ui::render(&mut app.m, a.w, a.h);
        let row = app
            .m
            .buttons
            .iter()
            .find(|b| b.1 == Action::CaptureDefaults)
            .unwrap()
            .0;
        app.m.cursor = (row.x + row.w / 2, row.y + row.h / 2);
        app.click(WM_LBUTTONDOWN);
        assert!(app.m.cap.is_none() && app.m.menu == Menu::Closed);
    }
}
#[test]
fn settings_and_conflicts() {
    unsafe {
        crate::draw::start();
        let (send, recv) = channel();
        let mut app = App::new(null_mut(), null_mut(), send, recv);
        let a = r(0, 0, 860, 540);
        app.m.cap = Some(Capture::new(Image::new(a.w, a.h, 0xff6497cf), a, a, vec![]));
        let click = |app: &mut App, action: Action| {
            let _ = ui::render(&mut app.m, a.w, a.h);
            let area = app
                .m
                .buttons
                .iter()
                .find(|item| item.1 == action)
                .unwrap()
                .0;
            if matches!(action, Action::Language(_)) {
                assert!(area.y >= 65 && area.end().1 <= a.h && area.x >= 0 && area.end().0 <= a.w);
            }
            app.m.cursor = (area.x + area.w / 2, area.y + area.h / 2);
            assert!(app.m.hit().unwrap().1 == action);
            app.click(WM_LBUTTONDOWN)
        };
        click(&mut app, Action::Menu(Menu::Settings));
        let anchor = app.m.menu_at;
        click(&mut app, Action::Notifications);
        assert!(!app.m.prefs.notifications && app.m.menu == Menu::Settings);
        for lang in crate::i18n::LANGUAGES {
            click(&mut app, Action::Languages);
            click(&mut app, Action::Language(lang.code));
            assert_eq!(app.m.prefs.language, lang.code);
            assert_eq!(tr!(settings), lang.settings);
            assert!(!app.m.prefs.notifications);
            assert!(app.m.menu == Menu::Settings);
        }
        click(&mut app, Action::Languages);
        click(&mut app, Action::Language("ru"));
        click(&mut app, Action::Notifications);
        assert!(app.m.prefs.notifications);
        assert!(!app.m.startup);
        click(&mut app, Action::Autostart);
        assert!(app.m.startup && app.m.menu == Menu::Settings);
        click(&mut app, Action::Autostart);
        assert!(!app.m.startup);
        for hours in crate::files::RETENTION {
            click(&mut app, Action::Retention(hours));
            assert_eq!(app.m.prefs.keep_hours, hours);
        }
        for delay in crate::keys::DELAYS {
            click(&mut app, Action::Delay(delay));
            assert_eq!(app.m.prefs.delay, delay);
        }
        for fps in crate::keys::FRAME_RATES {
            click(&mut app, Action::Fps(fps));
            assert_eq!(app.m.prefs.fps, fps);
            assert!(app.m.menu == Menu::Settings);
        }
        click(&mut app, Action::Shortcuts);
        assert!(app.m.key_index.is_none());
        for (i, default) in DEFAULTS.into_iter().enumerate() {
            click(&mut app, Action::ChooseKey(i));
            assert_eq!(app.m.key_index, Some(i));
            app.shortcut_input(0x41, MOD_ALT);
            assert_eq!(app.m.prefs.keys[i], Chord(MOD_ALT, 0x41));
            click(&mut app, Action::ClearKey(i));
            assert_eq!(app.m.prefs.keys[i], Chord::OFF);
            assert_eq!(app.bindings.ids[i], 0);
            click(&mut app, Action::DefaultKey(i));
            assert_eq!(app.m.prefs.keys[i], default);
        }
        click(&mut app, Action::ChooseKey(3));
        app.event((app.main, WM_HOTKEY, 1, 0));
        assert_eq!(app.m.key_error, Some(tr!(key_in_use)));
        assert_eq!(app.m.prefs.keys, DEFAULTS);
        app.shortcut_input(65, 0);
        assert!(app.m.key_error.is_some());
        app.key(27);
        assert!(app.m.key_index.is_none() && app.m.menu == Menu::Hotkeys);
        click(&mut app, Action::ChooseKey(2));
        app.shortcut_input(119, 0);
        assert_eq!(app.m.prefs.keys[2], Chord(0, 119));
        click(&mut app, Action::DefaultKey(2));
        app.sync_photo(true);
        assert_eq!(app.bindings.ids[0], 0);
        click(&mut app, Action::ChooseKey(0));
        app.shortcut_input(0x47, MOD_CONTROL | MOD_ALT);
        assert_ne!(app.bindings.ids[0], 0);
        click(&mut app, Action::ChooseKey(0));
        app.shortcut_input(46, 0);
        assert_eq!(app.bindings.ids[0], 0);
        click(&mut app, Action::DefaultKey(0));
        assert_eq!(app.bindings.ids[0], 0);
        assert!(app.bindings.ids[1..].iter().all(|id| *id != 0));
        app.sync_photo(false);
        assert_ne!(app.bindings.ids[0], 0);
        click(&mut app, Action::Shortcuts);
        assert!(app.m.menu == Menu::Settings);
        assert_eq!(app.m.menu_at, anchor);
        click(&mut app, Action::Shortcuts);
        app.key(27);
        assert!(app.m.menu == Menu::Settings);
        app.m.menu = Menu::Closed;
        app.m.mode = Mode::Video;
        for y in [20, 300] {
            app.m.cap.as_mut().unwrap().region = Some(Selection {
                area: r(60, y, 400, 200),
                ..Default::default()
            });
            for fps in crate::keys::FRAME_RATES {
                click(&mut app, Action::Menu(Menu::FrameRates));
                click(&mut app, Action::Fps(fps));
                assert!(app.m.menu == Menu::Closed && app.m.recording.is_none());
                assert_eq!(app.m.prefs.fps, fps);
            }
        }
    }
}
#[test]
fn cursor_over_selection_and_toolbar() {
    let mut state = CursorMap::default();
    let mut m = Model::new();
    let area = r(0, 0, 1200, 800);
    m.cap = Some(Capture::new(
        Image::new(area.w, area.h, 0xff121212),
        area,
        area,
        vec![],
    ));
    for scale in [1.0, 1.25, 1.5] {
        m.scale = scale;
        m.buttons = vec![
            (r(100, 10, 346, 50), Action::Nothing, ""),
            (r(108, 18, 34, 34), Action::EditMode, ""),
        ];
        let pt = |x: i32, y: i32| ((x as f32 * scale) as i32, (y as f32 * scale) as i32);
        state.update(null_mut(), &m, false);
        for x in 0..800 {
            assert_eq!(state.icon(pt(x, 300)), IDC_CROSS)
        }
        assert_eq!(state.icon(pt(120, 25)), IDC_HAND);
        assert_eq!(state.icon(pt(103, 14)), IDC_ARROW);
        state.update(null_mut(), &m, true);
        assert_eq!(state.icon(pt(120, 25)), IDC_CROSS);
    }
    m.cap = None;
    state.update(null_mut(), &m, false);
    assert_eq!(state.icon((640, 300)), IDC_ARROW);
}
#[test]
fn drag_across_displays_preserves_both_images() {
    unsafe {
        crate::draw::start();
        let (send, recv) = channel();
        let mut app = App::new(null_mut(), null_mut(), send, recv);
        let top = r(0, 0, 900, 600);
        let bottom = r(0, 600, 900, 600);
        let mut screen = Image::new(900, 1200, 0xff123456);
        screen.pixels[900 * 600..].fill(0xffabcdef);
        let mut cap = Capture::new(screen, r(0, -600, 900, 1200), bottom, vec![]);
        cap.displays.push(top);
        app.m.cap = Some(cap);
        app.m.prefs.editing = true;
        app.m.shape = Shape::Monitor;
        assert_eq!(app.m.candidate((100, 450)).unwrap().area, top);
        assert_eq!(app.m.cap.as_ref().unwrap().monitor, bottom);
        app.m.shape = Shape::All;
        assert_eq!(
            app.m.candidate((100, 450)).unwrap().area,
            r(0, 0, 900, 1200)
        );
        app.m.shape = Shape::Rect;
        app.mouse(WM_LBUTTONDOWN, 100 | (450 << 16));
        app.mouse(WM_MOUSEMOVE, 500 | (710 << 16));
        app.mouse(WM_LBUTTONUP, 500 | (750 << 16));
        let cap = app.m.cap.as_ref().unwrap();
        assert_eq!(cap.monitor, top);
        let image = cap.doc.as_ref().unwrap().render();
        assert_eq!(image.area(), r(0, 0, 400, 300));
        assert_eq!(image.get((100, 149)), 0xff123456);
        assert_eq!(image.get((100, 150)), 0xffabcdef);
        let _ = ui::render(&mut app.m, 900, 1200);
        assert!(app.m.buttons.iter().all(|(a, _, _)| a.end().1 <= 600));
    }
}
#[test]
fn edit_geometry_and_style_in_capture() {
    unsafe {
        crate::draw::start();
        let (send, recv) = channel();
        let mut app = App::new(null_mut(), null_mut(), send, recv);
        let all = r(0, 0, 1100, 760);
        let mut cap = Capture::new(Image::new(all.w, all.h, 0xffffffff), all, all, vec![]);
        let sel = Selection {
            area: r(100, 80, 900, 520),
            ..Default::default()
        };
        cap.doc = Some(Doc::new(&cap.screen, sel.clone()));
        cap.region = Some(sel);
        app.m.cap = Some(cap);
        let render = |app: &mut App| {
            let _ = ui::render(&mut app.m, all.w, all.h);
        };
        let pos = |x: i32, y: i32| (x | (y << 16)) as isize;
        let drag = |app: &mut App, from: P, to: P| {
            app.mouse(WM_LBUTTONDOWN, pos(from.0, from.1));
            app.mouse(WM_MOUSEMOVE, pos((from.0 + to.0) / 2, (from.1 + to.1) / 2));
            app.mouse(WM_LBUTTONUP, pos(to.0, to.1));
        };
        let find = |app: &mut App, cmd: Action| {
            render(app);
            app.m.buttons.iter().find(|i| i.1 == cmd).unwrap().0
        };
        let click = |app: &mut App, cmd: Action| {
            let a = find(app, cmd);
            let p = (a.x + a.w / 2, a.y + a.h / 2);
            drag(app, p, p)
        };
        click(&mut app, Action::Tool(Tool::Cover));
        click(&mut app, Action::Menu(Menu::Palette));
        click(&mut app, Action::Color(COLORS[16]));
        app.key(27);
        render(&mut app);
        drag(&mut app, (150, 150), (240, 230));
        assert_eq!(app.m.doc().unwrap().render().get((80, 100)), COLORS[16]);
        drag(&mut app, (240, 230), (310, 260));
        assert_eq!(app.m.selected().unwrap().extent(), r(50, 70, 160, 110));
        click(&mut app, Action::Tool(Tool::Arrow));
        drag(&mut app, (350, 200), (450, 300));
        assert_eq!(app.m.selected().unwrap().size, 4);
        drag(&mut app, (450, 300), (510, 330));
        assert_eq!(
            app.m.selected().unwrap().points,
            vec![(250, 120), (410, 250)]
        );
        assert_eq!(app.m.selected().unwrap().size, 4);
        app.action(Action::Undo);
        assert_eq!(app.m.doc().unwrap().marks[1].points[1], (350, 220));
        app.action(Action::Redo);
        click(&mut app, Action::Tool(Tool::Pointer));
        drag(&mut app, (430, 265), (500, 295));
        assert_eq!(
            app.m.selected().unwrap().points,
            vec![(320, 150), (480, 280)]
        );
        click(&mut app, Action::Menu(Menu::Palette));
        let opacity = find(&mut app, Action::Slider(Slider::Opacity));
        drag(
            &mut app,
            (opacity.x, opacity.y + 10),
            (opacity.x + 122, opacity.y + 10),
        );
        assert!((126..=129).contains(&(app.m.selected().unwrap().color >> 24)));
        let width = find(&mut app, Action::Slider(Slider::Width));
        drag(
            &mut app,
            (width.x, width.y + 10),
            (width.x + width.w + 50, width.y + 10),
        );
        assert_eq!(app.m.selected().unwrap().size, 32);
        assert_eq!(app.m.selected().unwrap().points[1], (480, 280));
        click(&mut app, Action::Custom);
        for ch in "F0973A".bytes() {
            app.event((app.over, WM_CHAR, ch as usize, 0));
        }
        click(&mut app, Action::ConfirmColor);
        assert_eq!(app.m.selected().unwrap().color & 0xffffff, 0xf0973a);
        app.key(27);
        app.key(46);
        assert_eq!(app.m.doc().unwrap().marks.len(), 1);
        app.action(Action::Undo);
        app.action(Action::Undo);
        app.action(Action::Undo);
        let d = app.m.doc().unwrap();
        assert_eq!(d.marks[1].size, 4);
        assert_eq!(d.marks[1].color & 0xffffff, COLORS[16] & 0xffffff);
        assert!(d.marks[1].color >> 24 < 255);
        app.action(Action::Undo);
        assert_eq!(app.m.doc().unwrap().marks[1].color, COLORS[16]);
        click(&mut app, Action::Tool(Tool::Marker));
        click(&mut app, Action::Menu(Menu::Palette));
        let width = find(&mut app, Action::Slider(Slider::Width));
        drag(
            &mut app,
            (width.x, width.y + 10),
            (width.x + width.w - 1, width.y + 10),
        );
        assert_eq!(app.m.style().2, 64);
        app.key(27);
        render(&mut app);
        drag(&mut app, (210, 370), (350, 370));
        let d = app.m.doc().unwrap();
        assert_eq!(d.marks[2].size, 64);
        assert_ne!(d.render().get((145, 290)), 0xffffffff);
    }
}
#[test]
fn muted_copy_keeps_last_png() {
    crate::draw::start();
    let (send, recv) = channel();
    let mut app = App::new(null_mut(), null_mut(), send, recv);
    app.notify(Kind::Info, tr!(settings));
    assert!(app.notice.is_some());
    unsafe { app.action(Action::Notifications) }
    assert!(app.notice.is_none());
    for kind in [Kind::Info, Kind::Shot, Kind::Movie] {
        app.notify(kind, tr!(shot_copied));
        assert!(app.notice.is_none());
    }
    let img = Image::new(32, 32, 0xffffffff);
    app.m.feedback(tr!(copying));
    assert!(app.m.toast.is_none());
    app.clipboard(tr::image(&img), tr!(shot_copied));
    assert!(app.m.last_png.is_some());
    assert!(app.notice.is_none() && app.m.toast.is_none());
    unsafe { app.action(Action::Notifications) }
    app.notify(Kind::Info, tr!(settings));
    assert!(app.notice.is_some());
}
