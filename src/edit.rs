use crate::draw::*;
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Shape {
    #[default]
    Rect,
    Square,
    Circle,
    Oval,
    Round,
    Free,
    Window,
    Monitor,
    All,
    Last,
}
pub fn shapes() -> [(Shape, &'static str, u32); 10] {
    [
        (Shape::Rect, tr!(rectangle), 0xe7b3),
        (Shape::Square, tr!(square), 0xe739),
        (Shape::Circle, tr!(circle), 0xea3a),
        (Shape::Oval, tr!(ellipse), 0xea3b),
        (Shape::Round, tr!(rounded), 0xe91b),
        (Shape::Free, tr!(freeform), 0xedc6),
        (Shape::Window, tr!(window), 0xe8a7),
        (Shape::Monitor, tr!(monitor), 0xe7f4),
        (Shape::All, tr!(full_screen), 0xe740),
        (Shape::Last, tr!(last_region), 0xe81c),
    ]
}
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Tool {
    #[default]
    Pen,
    Pointer,
    Marker,
    Arrow,
    Box,
    Oval,
    Cover,
    Text,
}
impl Tool {
    pub fn max_size(self) -> i32 {
        if self == Tool::Marker {
            64
        } else {
            32
        }
    }
}
pub fn tools() -> [(Tool, u32, &'static str); 8] {
    [
        (Tool::Pointer, 0xe8b0, tr!(select_tool)),
        (Tool::Pen, 0xed63, tr!(pen)),
        (Tool::Marker, 0xe7e6, tr!(marker)),
        (Tool::Arrow, 0xe8b2, tr!(arrow)),
        (Tool::Box, 0xe739, tr!(outline)),
        (Tool::Oval, 0xea3a, tr!(oval_tool)),
        (Tool::Cover, 0xe91f, tr!(fill)),
        (Tool::Text, 0xe8d2, tr!(text_tool)),
    ]
}
pub const COLORS: [u32; 30] = [
    0xff101114, 0xffffffff, 0xffd5d7dc, 0xffaaadb4, 0xff747982, 0xff484c55, 0xffbc1655, 0xffff3838,
    0xffff640f, 0xffffa31a, 0xffffce15, 0xffffef34, 0xffafe727, 0xff39d91d, 0xff008c64, 0xff00b2c8,
    0xff1261ee, 0xff3f16cd, 0xff7623dc, 0xff650576, 0xffffd6bd, 0xffcf9a68, 0xff96562c, 0xff633b2c,
    0xffff82ef, 0xffffba7b, 0xfffffc89, 0xff87ffab, 0xff7ddaff, 0xffc0b6ff,
];
#[derive(Clone, PartialEq, Debug)]
pub struct Mark {
    pub tool: Tool,
    pub points: Vec<P>,
    pub color: u32,
    pub size: i32,
    pub text: String,
}
impl Mark {
    fn head(&self) -> [P; 3] {
        let a = self.points[0];
        let b = *self.points.last().unwrap();
        let x = (b.0 - a.0) as f32;
        let y = (b.1 - a.1) as f32;
        let k = x.hypot(y).max(1.);
        let d = (self.size as f32 * 4. + 6.).min(k);
        let wing = |v: f32| {
            (
                (b.0 as f32 + (-x + v * y) * d / k) as i32,
                (b.1 as f32 + (-y - v * x) * d / k) as i32,
            )
        };
        [wing(0.5), b, wing(-0.5)]
    }
    pub fn draw(&self, c: &Canvas) {
        let p = &self.points;
        let a = p[0];
        let b = *p.last().unwrap();
        let bb = bounds(a, b);
        let col = self.color;
        let t = self.size as f32;
        match self.tool {
            Tool::Pointer => {}
            Tool::Pen => c.line(p, col, t),
            Tool::Marker => c.line(p, col, t),
            Tool::Oval => c.ellipse(bb, col, t),
            Tool::Box => c.path(bb, 1, col, t),
            Tool::Cover => c.rect(bb, col),
            Tool::Text => c.label(
                r(a.0, a.1, 12000, 22 + self.size * 5),
                &self.text,
                15 + self.size * 5,
                col,
                0,
                false,
                true,
            ),
            Tool::Arrow => {
                c.line(&[a, b], col, t);
                c.line(&self.head(), col, t)
            }
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Handle {
    Move,
    End(usize),
    Edge(i32, i32),
}

fn distance(p: P, a: P, b: P) -> f32 {
    let (x, y) = ((b.0 - a.0) as f32, (b.1 - a.1) as f32);
    let (u, v) = ((p.0 - a.0) as f32, (p.1 - a.1) as f32);
    let k = ((u * x + v * y) / (x * x + y * y).max(1.)).clamp(0., 1.);
    (u - x * k).hypot(v - y * k)
}
impl Mark {
    pub fn extent(&self) -> R {
        let (x, y) = self.points[0];
        if self.tool == Tool::Text {
            let h = 22 + self.size * 5;
            let w = crate::typeface::label(
                r(0, 0, 12000, h),
                &self.text,
                (h - 7) as f32,
                0xffffffff,
                0,
                true,
            )
            .map_or(h, |(_, b)| b.x + b.w);
            return r(x, y, w, h);
        }
        let mut b = r(x, y, 0, 0);
        for &(u, v) in &self.points {
            let end = b.end();
            b = bounds((b.x.min(u), b.y.min(v)), (end.0.max(u), end.1.max(v)));
        }
        b
    }
    pub fn handles(&self) -> Vec<(P, Handle)> {
        if self.tool == Tool::Arrow {
            return self
                .points
                .iter()
                .enumerate()
                .map(|(i, &p)| (p, Handle::End(i)))
                .collect();
        }
        let b = self.extent();
        let mut out = vec![];
        for x in -1..=1 {
            for y in -1..=1 {
                if (x == 0 && y == 0) || (self.tool == Tool::Text && (x == 0 || y == 0)) {
                    continue;
                }
                if (b.w == 0 && x != 0) || (b.h == 0 && y != 0) {
                    continue;
                }
                out.push((
                    (b.x + (x + 1) * b.w / 2, b.y + (y + 1) * b.h / 2),
                    Handle::Edge(x, y),
                ))
            }
        }
        out
    }
    fn contains(&self, p: P, tol: f32) -> bool {
        let radius = tol + self.size as f32 / 2.;
        if self.tool == Tool::Arrow
            && self
                .head()
                .windows(2)
                .any(|s| distance(p, s[0], s[1]) <= radius)
        {
            return true;
        }
        if matches!(self.tool, Tool::Arrow | Tool::Pen | Tool::Marker) {
            return distance(p, self.points[0], self.points[0]) <= radius
                || self
                    .points
                    .windows(2)
                    .any(|s| distance(p, s[0], s[1]) <= radius);
        }
        let q = self.extent();
        if !q.pad(-(radius.ceil() as i32)).has(p) {
            return false;
        }
        match self.tool {
            Tool::Box => !q.pad(radius as i32).has(p),
            Tool::Oval => {
                let (rx, ry) = ((q.w as f32 * 0.5).max(1.), (q.h as f32 * 0.5).max(1.));
                let u = (p.0 - q.x) as f32 - rx;
                let v = (p.1 - q.y) as f32 - ry;
                let angle = (v / ry).atan2(u / rx);
                (u - rx * angle.cos()).hypot(v - ry * angle.sin()) <= radius
            }
            _ => true,
        }
    }
    pub fn changed(&self, handle: Handle, start: P, now: P, limit: R) -> Self {
        let mut next = self.clone();
        let delta = (now.0 - start.0, now.1 - start.1);
        let b = self.extent();
        let end = b.end();
        match handle {
            Handle::Move => {
                let dx = delta.0.clamp((-b.x).min(0), (limit.w - end.0).max(0));
                let dy = delta.1.clamp((-b.y).min(0), (limit.h - end.1).max(0));
                for p in &mut next.points {
                    p.0 += dx;
                    p.1 += dy;
                }
            }
            Handle::End(i) => {
                let a = self.points[i];
                next.points[i] = limit.inside((a.0 + delta.0, a.1 + delta.1))
            }
            Handle::Edge(x, y) => {
                let span = |a: i32, z: i32, side: i32, d: i32, max: i32| match side {
                    -1 => ((a + d).clamp(0, (z - 1).max(0)), z),
                    1 => (a, (z + d).clamp(a + 1, max.max(a + 1))),
                    _ => (a, z),
                };
                let (left, right) = span(b.x, end.0, x, delta.0, limit.w);
                let (top, bottom) = span(b.y, end.1, y, delta.1, limit.h);
                if self.tool == Tool::Text {
                    let kx = (right - left) as f32 / b.w.max(1) as f32;
                    let ky = (bottom - top) as f32 / b.h.max(1) as f32;
                    let k = if (kx - 1.).abs() > (ky - 1.).abs() {
                        kx
                    } else {
                        ky
                    };
                    next.size = (((b.h as f32 * k - 22.) / 5.).round() as i32).clamp(1, 32);
                    let nb = next.extent();
                    next.points[0] = (
                        if x < 0 { end.0 - nb.w } else { b.x },
                        if y < 0 { end.1 - nb.h } else { b.y },
                    );
                } else {
                    for p in &mut next.points {
                        p.0 = left
                            + (((p.0 - b.x) as f64 * (right - left) as f64) / b.w.max(1) as f64)
                                .round() as i32;
                        p.1 = top
                            + (((p.1 - b.y) as f64 * (bottom - top) as f64) / b.h.max(1) as f64)
                                .round() as i32;
                    }
                }
            }
        }
        next
    }
}
#[derive(Default, Clone)]
pub struct Selection {
    pub area: R,
    pub shape: Shape,
    pub points: Vec<P>,
    pub radius: i32,
}
impl Selection {
    pub fn from_drag(a: P, mut b: P, shape: Shape, radius: i32, points: Vec<P>) -> Self {
        if matches!(shape, Shape::Square | Shape::Circle) {
            let s = (b.0 - a.0).abs().min((b.1 - a.1).abs());
            b = (
                a.0 + s * (b.0 - a.0).signum(),
                a.1 + s * (b.1 - a.1).signum(),
            )
        }
        let mut area = bounds(a, b);
        if shape == Shape::Free {
            for &(x, y) in &points {
                let (u, v) = area.end();
                area = bounds((area.x.min(x), area.y.min(y)), (u.max(x), v.max(y)))
            }
        }
        Self {
            area,
            shape,
            points,
            radius,
        }
    }
    pub fn mask(&self, c: &Canvas, col: u32) {
        match self.shape {
            Shape::Circle | Shape::Oval => c.ellipse(self.area, col, 0.),
            Shape::Round => c.round(self.area, self.radius, col),
            Shape::Free => c.poly(&self.points, col),
            _ => c.rect(self.area, col),
        }
    }
    pub fn shaped(&self) -> bool {
        matches!(
            self.shape,
            Shape::Circle | Shape::Oval | Shape::Free | Shape::Round
        )
    }
    pub fn alpha(&self) -> Vec<u8> {
        if !self.shaped() {
            return vec![];
        }
        let a = self.area;
        let mut img = Image::new(a.w, a.h, 0);
        {
            let c = img.paint();
            c.transform(-a.x, -a.y, 1.);
            self.mask(&c, 0xffffffff)
        }
        img.pixels.into_iter().map(|p| (p >> 24) as u8).collect()
    }
}
pub fn apply_alpha(pixels: &mut [u32], mask: &[u8], opaque: bool) {
    for (p, &a) in pixels.iter_mut().zip(mask) {
        if a == 255 {
            continue;
        }
        let k = a as u32;
        let q = *p;
        *p = if opaque { 0xff000000 } else { k << 24 }
            | ((((q >> 16) & 255) * k / 255) << 16)
            | ((((q >> 8) & 255) * k / 255) << 8)
            | ((q & 255) * k / 255);
    }
}
enum Change {
    Remove(usize),
    Insert(usize, Mark),
    Replace(usize, Mark),
}
pub struct Doc {
    pub base: Image,
    pub selection: Selection,
    pub marks: Vec<Mark>,
    pub selected: Option<usize>,
    undo: Vec<Change>,
    redo: Vec<Change>,
}
impl Doc {
    pub fn new(screen: &Image, selection: Selection) -> Self {
        Self {
            base: screen.crop(selection.area),
            selection,
            marks: vec![],
            selected: None,
            undo: vec![],
            redo: vec![],
        }
    }
    pub fn selected(&self) -> Option<&Mark> {
        self.marks.get(self.selected?)
    }
    pub fn pick(&self, p: P, tol: f32, any: bool) -> Option<(usize, Handle)> {
        if let Some(i) = self.selected {
            let m = self.marks.get(i)?;
            if let Some((_, h)) = m
                .handles()
                .into_iter()
                .min_by(|a, b| distance(p, a.0, a.0).total_cmp(&distance(p, b.0, b.0)))
                .filter(|(pos, _)| distance(p, *pos, *pos) <= tol * 1.5)
            {
                return Some((i, h));
            }
            if m.contains(p, tol)
                || (!matches!(m.tool, Tool::Arrow | Tool::Pen | Tool::Marker) && m.extent().has(p))
            {
                return Some((i, Handle::Move));
            }
        }
        if !any {
            return None;
        }
        self.marks
            .iter()
            .rposition(|m| m.contains(p, tol))
            .or_else(|| {
                self.marks
                    .iter()
                    .rposition(|m| matches!(m.tool, Tool::Box | Tool::Oval) && m.extent().has(p))
            })
            .map(|i| (i, Handle::Move))
    }
    fn apply(&mut self, change: Change) -> Change {
        self.selected = None;
        match change {
            Change::Remove(i) => Change::Insert(i, self.marks.remove(i)),
            Change::Insert(i, m) => {
                self.marks.insert(i, m);
                Change::Remove(i)
            }
            Change::Replace(i, m) => Change::Replace(i, std::mem::replace(&mut self.marks[i], m)),
        }
    }
    pub fn undo(&mut self) {
        if let Some(m) = self.undo.pop() {
            let inv = self.apply(m);
            self.redo.push(inv);
        }
    }
    pub fn redo(&mut self) {
        if let Some(m) = self.redo.pop() {
            let inv = self.apply(m);
            self.undo.push(inv);
        }
    }
    fn remember(&mut self, change: Change) {
        self.redo.clear();
        // Keep only annotation deltas, never a bitmap per edit.
        if self.undo.len() >= 256 {
            self.undo.remove(0);
        }
        self.undo.push(change);
    }
    pub fn add(&mut self, m: Mark) {
        self.selected = None;
        self.remember(Change::Remove(self.marks.len()));
        self.marks.push(m);
    }
    pub fn delete(&mut self) {
        if let Some(i) = self.selected.take() {
            let old = self.marks.remove(i);
            self.remember(Change::Insert(i, old))
        }
    }
    pub fn finish_change(&mut self, old: Mark, cancel: bool) {
        if let Some(i) = self.selected {
            if cancel {
                self.marks[i] = old;
            } else if self.marks[i] != old {
                self.remember(Change::Replace(i, old));
            }
        }
    }
    pub fn render(&self) -> Image {
        let mut img = self.base.clone();
        {
            let c = img.paint();
            for m in &self.marks {
                m.draw(&c)
            }
        }
        apply_alpha(&mut img.pixels, &self.selection.alpha(), false);
        img
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn repeat() {
        let base = Image::new(200, 100, 0xff0099ff);
        let sel = Selection::from_drag((85, 75), (12, 14), Shape::Circle, 8, vec![]);
        assert_eq!(sel.area, r(24, 14, 61, 61));
        let mut first = Doc::new(&base, sel.clone());
        first.add(Mark {
            tool: Tool::Arrow,
            points: vec![(0, 0), (7, 7)],
            color: 0xffffffff,
            size: 4,
            text: String::new(),
        });
        for _ in 0..1000 {
            let next = Doc::new(&base, sel.clone());
            assert_eq!(next.base.pixels.len(), 3721);
            assert!(next.marks.is_empty());
            first.undo();
            assert!(first.marks.is_empty());
            first.redo();
            assert_eq!(first.marks.len(), 1)
        }
    }
    #[test]
    fn alpha() {
        let mut p = [0xffffffff; 3];
        apply_alpha(&mut p, &[0, 128, 255], false);
        assert_eq!(p, [0, 0x80808080, 0xffffffff])
    }
}
#[test]
fn resize_preserves_width_and_history() {
    for tool in [Tool::Box, Tool::Oval, Tool::Cover, Tool::Marker, Tool::Pen] {
        let mut d = Doc::new(
            &Image::new(300, 240, 0xffffffff),
            Selection {
                area: r(0, 0, 300, 240),
                ..Default::default()
            },
        );
        let m = Mark {
            tool,
            points: vec![(140, 130), (40, 30)],
            color: 0x9fe55738,
            size: 7,
            text: String::new(),
        };
        d.add(m.clone());
        d.selected = Some(0);
        let (_, handle) = d.pick((140, 80), 5., true).unwrap();
        assert_eq!(handle, Handle::Edge(1, 0));
        let resized = m.changed(handle, (140, 80), (222, 68), d.base.area());
        assert_eq!(resized.size, 7);
        assert_eq!(resized.extent(), r(40, 30, 182, 100));
        d.marks[0] = resized.clone();
        d.finish_change(m.clone(), false);
        d.undo();
        assert_eq!(d.marks[0], m);
        d.redo();
        assert_eq!(d.marks[0], resized);
        d.selected = Some(0);
        d.marks[0] = resized.changed(Handle::Move, (100, 100), (500, 500), d.base.area());
        assert_eq!(d.marks[0].extent().end(), (300, 240));
        d.finish_change(resized.clone(), true);
        assert_eq!(d.marks[0], resized);
    }
}
#[test]
fn fill_uses_selected_color_and_alpha_without_handles() {
    crate::draw::start();
    let mut d = Doc::new(
        &Image::new(80, 60, 0xffffffff),
        Selection {
            area: r(0, 0, 80, 60),
            ..Default::default()
        },
    );
    d.add(Mark {
        tool: Tool::Cover,
        points: vec![(10, 10), (70, 50)],
        color: 0x800000ff,
        size: 4,
        text: String::new(),
    });
    d.selected = Some(0);
    let selected = d.render();
    let px = selected.get((20, 20));
    assert_eq!(px & 255, 255);
    assert!((126..=129).contains(&((px >> 16) & 255)));
    d.selected = None;
    assert_eq!(selected.pixels, d.render().pixels);
}
