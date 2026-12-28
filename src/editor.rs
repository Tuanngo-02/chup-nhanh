//! Toàn bộ trạng thái và giao diện của màn hình chụp. Không phụ thuộc cửa sổ,
//! nên có thể kiểm thử bằng một ảnh giả lập.
use std::collections::BTreeMap;

use crate::gfx::{Gfx, Image, LINE_H, P, Surface, text_width};

const COLORS: [u32; 7] =
    [0xffe53935, 0xfffb8c00, 0xfffdd835, 0xff43a047, 0xff1e88e5, 0xff222222, 0xffffffff];
const YELLOW: usize = 2;

const STROKE: [f32; 3] = [2.5, 5., 9.];
const MARKER: [f32; 3] = [14., 22., 34.];
const TEXT_PX: [f32; 3] = [18., 26., 38.];
const BADGE_R: [f32; 3] = [14., 19., 27.];
const BLOCK: [f32; 3] = [10., 16., 24.];
/// Bán kính cục tẩy của ba nút cỡ; lăn chuột chọn cỡ bất kỳ trong khoảng ERASER_MIN..ERASER_MAX.
const ERASER: [f32; 3] = [8., 16., 32.];
const ERASER_MIN: f32 = 3.;
const ERASER_MAX: f32 = 90.;

const ACCENT: u32 = 0xff1e88e5;
const DARK: u32 = 0xff222222;
const LABEL_BG: u32 = 0xf0282828;
const CELL: f32 = 36.;
const PAD: f32 = 2.;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Tool { Move, Pen, Line, Arrow, Rect, Ellipse, Marker, Text, Badge, Mosaic, Eraser }

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Btn { Tool(Tool), Undo, Redo, Copy, Save, Close, Color(usize), Size(usize) }

const ROW1: [Btn; 16] = [
    Btn::Tool(Tool::Move), Btn::Tool(Tool::Pen), Btn::Tool(Tool::Line), Btn::Tool(Tool::Arrow),
    Btn::Tool(Tool::Rect), Btn::Tool(Tool::Ellipse), Btn::Tool(Tool::Marker), Btn::Tool(Tool::Text),
    Btn::Tool(Tool::Badge), Btn::Tool(Tool::Mosaic), Btn::Tool(Tool::Eraser), Btn::Undo, Btn::Redo, Btn::Copy, Btn::Save, Btn::Close,
];

/// Việc cửa sổ cần làm sau khi xử lý một thao tác.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Action { None, Redraw, Copy, Save, Close }

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Cursor { Arrow, Cross, Move, Nwse, Nesw, Ns, We, Text }

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Rect { pub l: i32, pub t: i32, pub r: i32, pub b: i32 }

impl Rect {
    pub fn w(&self) -> i32 { self.r - self.l }
    pub fn h(&self) -> i32 { self.b - self.t }
    fn has(&self, (x, y): P) -> bool {
        x >= self.l as f32 && x < self.r as f32 && y >= self.t as f32 && y < self.b as f32
    }
}

#[derive(Clone, Copy)]
pub struct Monitor { pub rect: Rect, pub scale: f32 }

#[derive(Clone)]
enum Kind {
    Pen(Vec<P>),
    Marker(Vec<P>),
    Line(P, P),
    Arrow(P, P),
    Rect(P, P),
    Ellipse(P, P),
    Mosaic(P, P),
    Text(P, Vec<u16>),
    Badge(P, usize),
}

/// Vùng đã tẩy: mỗi hàng là các đoạn [đầu, cuối) rời nhau, tăng dần. Tẩy đi tẩy lại
/// một chỗ không làm dữ liệu lớn thêm.
#[derive(Clone, Default)]
struct Cuts(BTreeMap<i32, Vec<(i32, i32)>>);

impl Cuts {
    fn add_disc(&mut self, (cx, cy): P, r: f32) {
        for y in (cy - r).ceil() as i32..=(cy + r).floor() as i32 {
            let half = (r * r - (y as f32 - cy).powi(2)).max(0.).sqrt();
            let (mut a, mut b) = ((cx - half).ceil() as i32, (cx + half).floor() as i32 + 1);
            if a >= b {
                continue;
            }
            let row = self.0.entry(y).or_default();
            // Gộp với mọi đoạn chạm vào đoạn mới.
            let i = row.partition_point(|s| s.1 < a);
            let j = row.partition_point(|s| s.0 <= b);
            if i < j {
                a = a.min(row[i].0);
                b = b.max(row[j - 1].1);
            }
            row.splice(i..j, [(a, b)]);
        }
    }

    fn has(&self, (x, y): P) -> bool {
        let x = x as i32;
        self.0.get(&(y as i32)).is_some_and(|row| row.iter().any(|s| x >= s.0 && x < s.1))
    }

    fn shift(&mut self, dx: i32, dy: i32) {
        let old = std::mem::take(&mut self.0);
        self.0 = old.into_iter().map(|(y, row)| (y + dy, row.iter().map(|s| (s.0 + dx, s.1 + dx)).collect())).collect();
    }
}

#[derive(Clone)]
struct Shape {
    kind: Kind,
    color: u32,
    size: usize,
    scale: f32,
    /// Vết tẩy gắn với hình nên di chuyển theo hình.
    cuts: Cuts,
}

/// (x, y, rộng, cao) của hai điểm bất kỳ.
fn span(a: P, b: P) -> (f32, f32, f32, f32) {
    (a.0.min(b.0), a.1.min(b.1), (a.0 - b.0).abs(), (a.1 - b.1).abs())
}

fn seg_dist(p: P, a: P, b: P) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let len2 = dx * dx + dy * dy;
    let t = if len2 == 0. { 0. } else { (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / len2).clamp(0., 1.) };
    (p.0 - a.0 - t * dx).hypot(p.1 - a.1 - t * dy)
}

impl Shape {
    fn stroke(&self) -> f32 { STROKE[self.size] * self.scale }
    fn text_px(&self) -> f32 { TEXT_PX[self.size] * self.scale }

    /// Vẽ hình, rồi trả lại nền cũ ở những chỗ đã tẩy.
    fn draw(&self, s: &mut Surface, clip: Option<Rect>) {
        let (w, h) = (s.w, s.h);
        let mut spans = vec![];
        for (&y, row) in self.cuts.0.range(0..h) {
            for &(a, b) in row {
                let (a, b) = (a.max(0), b.min(w));
                if a < b {
                    spans.push((y * w + a) as usize..(y * w + b) as usize);
                }
            }
        }
        let mut saved = vec![];
        if !spans.is_empty() {
            let px = s.px();
            spans.iter().for_each(|r| saved.extend_from_slice(&px[r.clone()]));
        }
        self.draw_whole(s, clip);
        if !spans.is_empty() {
            let (px, mut from) = (s.px(), 0);
            for r in spans {
                let n = r.len();
                px[r].copy_from_slice(&saved[from..from + n]);
                from += n;
            }
        }
    }

    /// Khung bao quanh mọi điểm ảnh của hình: (trái, trên, phải, dưới).
    fn bounds(&self) -> (f32, f32, f32, f32) {
        let around = |pts: &[P], pad: f32| {
            pts.iter().fold((f32::MAX, f32::MAX, f32::MIN, f32::MIN), |b, p| {
                (b.0.min(p.0 - pad), b.1.min(p.1 - pad), b.2.max(p.0 + pad), b.3.max(p.1 + pad))
            })
        };
        let w = self.stroke();
        match &self.kind {
            Kind::Pen(pts) => around(pts, w),
            Kind::Marker(pts) => around(pts, MARKER[self.size] * self.scale),
            Kind::Arrow(a, b) => around(&[*a, *b], w * 3. + 4.),
            Kind::Line(a, b) | Kind::Rect(a, b) | Kind::Ellipse(a, b) => around(&[*a, *b], w + 1.),
            Kind::Mosaic(a, b) => around(&[*a, *b], 1.),
            Kind::Badge(at, _) => around(&[*at], BADGE_R[self.size] * self.scale + 2.),
            Kind::Text(at, text) => {
                let px = self.text_px();
                let w = text.split(|&u| u == 10).map(|l| text_width(l, px, true)).fold(0., f32::max);
                let n = text.split(|&u| u == 10).count() as f32;
                around(&[*at, (at.0 + w, at.1 + n * px * LINE_H)], px * 0.25)
            }
        }
    }

    fn draw_whole(&self, s: &mut Surface, clip: Option<Rect>) {
        if let Kind::Mosaic(a, b) = self.kind {
            let (x, y, w, h) = span(a, b);
            let mut r = (x as i32, y as i32, (x + w) as i32, (y + h) as i32);
            if let Some(c) = clip {
                r = (r.0.max(c.l), r.1.max(c.t), r.2.min(c.r), r.3.min(c.b));
            }
            return s.mosaic(r, (BLOCK[self.size] * self.scale) as i32);
        }
        let g = Gfx::new(s.dc);
        if let Some(c) = clip {
            g.clip(c.l, c.t, c.w(), c.h());
        }
        let (c, width) = (self.color, self.stroke());
        match &self.kind {
            Kind::Pen(pts) => g.lines(pts, c, width),
            Kind::Marker(pts) => g.lines(pts, c & 0x00ff_ffff | 0x6600_0000, MARKER[self.size] * self.scale),
            Kind::Line(a, b) => g.lines(&[*a, *b], c, width),
            Kind::Arrow(a, b) => g.arrow(*a, *b, c, width),
            Kind::Rect(a, b) => {
                let (x, y, w, h) = span(*a, *b);
                g.rect(x, y, w, h, c, width);
            }
            Kind::Ellipse(a, b) => {
                let (x, y, w, h) = span(*a, *b);
                g.ellipse(x, y, w, h, c, width);
            }
            Kind::Text(at, text) => {
                let px = self.text_px();
                for (i, line) in text.split(|&u| u == 10).enumerate() {
                    g.text(line, at.0, at.1 + i as f32 * px * LINE_H, px, true, c);
                }
            }
            Kind::Badge(at, n) => {
                let r = BADGE_R[self.size] * self.scale;
                let ink = if c == COLORS[6] || c == COLORS[YELLOW] { DARK } else { 0xffffffff };
                g.disc(*at, r, c);
                g.text_center(&n.to_string(), *at, r * 1.15, true, ink);
            }
            Kind::Mosaic(..) => {}
        }
    }

    fn hit(&self, p: P) -> bool {
        if self.cuts.has(p) {
            return false;
        }
        let near = |pts: &[P], width: f32| {
            pts.len() == 1 && seg_dist(p, pts[0], pts[0]) < width / 2. + 6.
                || pts.windows(2).any(|s| seg_dist(p, s[0], s[1]) < width / 2. + 6.)
        };
        let inside = |x: f32, y: f32, w: f32, h: f32| p.0 >= x && p.1 >= y && p.0 <= x + w && p.1 <= y + h;
        match &self.kind {
            Kind::Pen(pts) => near(pts, self.stroke()),
            Kind::Marker(pts) => near(pts, MARKER[self.size] * self.scale),
            Kind::Line(a, b) | Kind::Arrow(a, b) => near(&[*a, *b], self.stroke() * 2.),
            Kind::Rect(a, b) => near(&[*a, (b.0, a.1), *b, (a.0, b.1), *a], self.stroke()),
            Kind::Ellipse(a, b) => {
                let (x, y, w, h) = span(*a, *b);
                let pts: Vec<P> = (0..=32)
                    .map(|i| {
                        let (s, c) = (i as f32 * std::f32::consts::TAU / 32.).sin_cos();
                        (x + w / 2. * (1. + c), y + h / 2. * (1. + s))
                    })
                    .collect();
                near(&pts, self.stroke())
            }
            Kind::Mosaic(a, b) => {
                let (x, y, w, h) = span(*a, *b);
                inside(x, y, w, h)
            }
            Kind::Text(at, text) => {
                let px = self.text_px();
                let w = text.split(|&u| u == 10).map(|l| text_width(l, px, true)).fold(0., f32::max);
                let n = text.split(|&u| u == 10).count() as f32;
                inside(at.0, at.1, w, n * px * LINE_H)
            }
            Kind::Badge(at, _) => seg_dist(p, *at, *at) <= BADGE_R[self.size] * self.scale,
        }
    }

    fn shift(&mut self, dx: f32, dy: f32) {
        let mv = |p: &mut P| *p = (p.0 + dx, p.1 + dy);
        self.cuts.shift(dx as i32, dy as i32); // tọa độ chuột luôn là số nguyên
        match &mut self.kind {
            Kind::Pen(pts) | Kind::Marker(pts) => pts.iter_mut().for_each(mv),
            Kind::Line(a, b) | Kind::Arrow(a, b) | Kind::Rect(a, b) | Kind::Ellipse(a, b) | Kind::Mosaic(a, b) => {
                mv(a);
                mv(b);
            }
            Kind::Text(at, _) | Kind::Badge(at, _) => mv(at),
        }
    }

    /// Kéo tới điểm mới khi đang vẽ; Shift giữ hình vuông/tròn hoặc góc 45°.
    fn extend(&mut self, p: P, shift: bool) {
        match &mut self.kind {
            Kind::Pen(pts) | Kind::Marker(pts) => {
                if shift {
                    pts.truncate(1);
                }
                pts.push(p);
            }
            Kind::Line(a, b) | Kind::Arrow(a, b) => {
                *b = p;
                if shift {
                    let (dx, dy) = (p.0 - a.0, p.1 - a.1);
                    let step = std::f32::consts::FRAC_PI_4;
                    let (s, c) = ((dy.atan2(dx) / step).round() * step).sin_cos();
                    let len = dx.hypot(dy);
                    *b = (a.0 + c * len, a.1 + s * len);
                }
            }
            Kind::Rect(a, b) | Kind::Ellipse(a, b) => {
                *b = p;
                if shift {
                    let (dx, dy) = (p.0 - a.0, p.1 - a.1);
                    let d = dx.abs().max(dy.abs());
                    *b = (a.0 + d.copysign(dx), a.1 + d.copysign(dy));
                }
            }
            Kind::Mosaic(_, b) => *b = p,
            Kind::Text(..) | Kind::Badge(..) => {}
        }
    }

    /// Hình quá nhỏ, coi như bấm nhầm.
    fn is_empty(&self) -> bool {
        match &self.kind {
            Kind::Line(a, b) | Kind::Arrow(a, b) | Kind::Rect(a, b) | Kind::Ellipse(a, b) | Kind::Mosaic(a, b) => {
                (a.0 - b.0).abs() < 3. && (a.1 - b.1).abs() < 3.
            }
            Kind::Text(_, s) => s.iter().all(|&u| u == 32 || u == 10),
            _ => false,
        }
    }
}

enum Drag {
    None,
    Select(P),
    MoveSel(P, Rect),
    Resize(i32, i32, P, Rect),
    Draw(Shape),
    MoveShape { index: usize, last: P, started: bool },
    Erase { last: P, started: bool },
}

/// Lựa chọn được nhớ giữa các lần chụp.
#[derive(Clone, Copy)]
pub struct Prefs { color: usize, marker: usize, size: usize, eraser: f32 }

impl Prefs {
    pub const DEFAULT: Prefs = Prefs { color: 0, marker: YELLOW, size: 1, eraser: ERASER[1] };
}

struct Panel { x: f32, y: f32, w: f32, h: f32, scale: f32, bounds: Rect, btns: Vec<(Btn, P)> }

pub struct Editor {
    shot: Surface,
    dim: Surface,
    canvas: Surface,
    pub frame: Surface,
    mons: Vec<Monitor>,
    sel: Option<Rect>,
    tool: Tool,
    pub prefs: Prefs,
    drag: Drag,
    typing: Option<Shape>,
    caret: bool,
    history: Vec<Vec<Shape>>,
    cur: usize,
    mouse: P,
}

impl Editor {
    pub fn new(mut shot: Surface, mons: Vec<Monitor>, prefs: Prefs) -> windows::core::Result<Self> {
        let (w, h) = (shot.w, shot.h);
        let mut dim = Surface::new(w, h)?;
        for (d, s) in dim.px().iter_mut().zip(shot.px()) {
            *d = *s >> 1 & 0x007f_7f7f;
        }
        let canvas = Surface::new(w, h)?;
        canvas.blit(shot.dc, 0, 0, w, h);
        Ok(Self {
            shot, dim, canvas, frame: Surface::new(w, h)?, mons, sel: None, tool: Tool::Move, prefs,
            drag: Drag::None, typing: None, caret: true, history: vec![vec![]], cur: 0, mouse: (-1., -1.),
        })
    }

    fn shapes(&self) -> &[Shape] { &self.history[self.cur] }

    fn monitor(&self, p: P) -> Monitor {
        *self.mons.iter().find(|m| m.rect.has(p)).unwrap_or(&self.mons[0])
    }

    fn rebuild(&mut self) {
        self.canvas.blit(self.shot.dc, 0, 0, self.shot.w, self.shot.h);
        for s in &self.history[self.cur] {
            s.draw(&mut self.canvas, None);
        }
    }

    fn add(&mut self, shape: Shape) {
        shape.draw(&mut self.canvas, None);
        let mut next = self.shapes().to_vec();
        next.push(shape);
        self.push_history(next);
    }

    fn push_history(&mut self, next: Vec<Shape>) {
        self.history.truncate(self.cur + 1);
        self.history.push(next);
        self.cur += 1;
    }

    fn commit_text(&mut self) {
        if let Some(s) = self.typing.take().filter(|s| !s.is_empty()) {
            self.add(s);
        }
    }

    fn step(&mut self, redo: bool) -> Action {
        if self.typing.take().is_some() && !redo {
            return Action::Redraw;
        }
        if redo && self.cur + 1 < self.history.len() {
            self.cur += 1;
        } else if !redo && self.cur > 0 {
            self.cur -= 1;
        }
        self.rebuild();
        Action::Redraw
    }

    /// Tẩy các ghi chú trên đoạn từ `a` tới `b`; ảnh chụp bên dưới giữ nguyên.
    fn erase(&mut self, a: P, b: P, started: &mut bool) {
        let r = self.prefs.eraser * self.monitor(b).scale;
        let steps = ((b.0 - a.0).hypot(b.1 - a.1) / (r / 4.).max(1.)).ceil().max(1.) as usize;
        let stamps: Vec<P> = (1..=steps)
            .map(|i| i as f32 / steps as f32)
            .map(|t| (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t))
            .collect();
        let touched: Vec<(usize, Vec<P>)> = (self.shapes().iter().enumerate())
            .filter_map(|(i, s)| {
                let (x1, y1, x2, y2) = s.bounds();
                let near = |p: &&P| p.0 + r >= x1 && p.0 - r <= x2 && p.1 + r >= y1 && p.1 - r <= y2;
                let cuts: Vec<_> = stamps.iter().filter(near).copied().collect();
                (!cuts.is_empty()).then_some((i, cuts))
            })
            .collect();
        if touched.is_empty() {
            return;
        }
        if !std::mem::replace(started, true) {
            self.push_history(self.shapes().to_vec());
        }
        for (i, cuts) in touched {
            for p in cuts {
                self.history[self.cur][i].cuts.add_disc(p, r);
            }
        }
        self.rebuild();
    }

    /// Bỏ hẳn những hình đã bị tẩy sạch, để không còn "bóng ma" khi di chuyển hay đánh số.
    fn drop_erased(&mut self) {
        const DUST: usize = 12; // vài điểm ảnh mờ còn sót ở rìa cũng coi như sạch
        let (w, h) = (self.shot.w, self.shot.h);
        let mut shapes = std::mem::take(&mut self.history[self.cur]);
        // `frame` sẽ được vẽ lại ngay sau đó nên dùng tạm làm nháp.
        let tmp = &mut self.frame;
        tmp.blit(self.shot.dc, 0, 0, w, h);
        shapes.retain(|s| {
            if s.cuts.0.is_empty() {
                s.draw(tmp, None);
                return true;
            }
            let b = s.bounds();
            let (l, t) = ((b.0 as i32).clamp(0, w), (b.1 as i32).clamp(0, h));
            let (r, b) = ((b.2 as i32 + 1).clamp(l, w), (b.3 as i32 + 1).clamp(t, h));
            let rows = || (t..b).map(|y| (y * w + l) as usize..(y * w + r) as usize);
            let before: Vec<u32> = { let px = tmp.px(); rows().flat_map(|i| px[i].to_vec()).collect() };
            s.draw(tmp, None);
            let px = tmp.px();
            let differs = |(a, b): &(&u32, &u32)| (*a ^ *b) & 0x00ff_ffff != 0;
            rows().flat_map(|i| &px[i]).zip(&before).filter(differs).count() > DUST
        });
        self.history[self.cur] = shapes;
        self.rebuild();
    }

    /// Lăn chuột: chỉnh cỡ cục tẩy.
    pub fn wheel(&mut self, notches: f32) -> Action {
        if self.tool != Tool::Eraser || self.sel.is_none() {
            return Action::None;
        }
        // Cục càng to thì mỗi nấc càng nhiều, để chỉnh nhanh mà vẫn mịn khi nhỏ.
        let step = (self.prefs.eraser * 0.15).max(1.);
        self.prefs.eraser = (self.prefs.eraser + notches * step).clamp(ERASER_MIN, ERASER_MAX);
        Action::Redraw
    }

    fn color_index(&self) -> usize {
        if self.tool == Tool::Marker { self.prefs.marker } else { self.prefs.color }
    }

    fn new_shape(&self, kind: Kind, p: P) -> Shape {
        Shape { kind, color: COLORS[self.color_index()], size: self.prefs.size, scale: self.monitor(p).scale, cuts: Cuts::default() }
    }

    // ---- Bố cục ----

    fn panel(&self) -> Option<Panel> {
        let sel = self.sel?;
        if matches!(self.drag, Drag::Select(_) | Drag::MoveSel(..) | Drag::Resize(..)) {
            return None;
        }
        let m = self.monitor(((sel.r - 1) as f32, (sel.b - 1) as f32));
        let k = m.scale;
        let (cell, pad) = (CELL * k, PAD * k);
        let (w, h) = (cell * ROW1.len() as f32 + pad * 2., cell * 2. + pad * 2.);
        let (gap, tip) = (8. * k, 28. * k);
        let b = m.rect;
        let x = (sel.r as f32 - w).min(b.r as f32 - w - 4.).max(b.l as f32 + 4.).round();
        let below = sel.b as f32 + gap;
        let above = sel.t as f32 - gap - h;
        let y = if below + h + tip <= b.b as f32 {
            below
        } else if above >= b.t as f32 {
            above
        } else {
            sel.b as f32 - gap - h - tip
        }
        .max(b.t as f32)
        .round();
        let row2 = (0..COLORS.len()).map(Btn::Color).chain((0..3).map(Btn::Size));
        let btns = (ROW1.into_iter().enumerate().map(|(i, b)| (b, i, 0.)))
            .chain(row2.enumerate().map(|(i, b)| (b, i, 1.)))
            .map(|(b, i, row)| (b, (x + pad + i as f32 * cell, y + pad + row * cell)))
            .collect();
        Some(Panel { x, y, w, h, scale: k, bounds: b, btns })
    }

    /// Some(Some(nút)) khi trên nút, Some(None) khi trên nền thanh công cụ.
    fn on_panel(&self, p: P) -> Option<Option<Btn>> {
        let t = self.panel()?;
        if p.0 < t.x || p.1 < t.y || p.0 >= t.x + t.w || p.1 >= t.y + t.h {
            return None;
        }
        let cell = CELL * t.scale;
        Some(t.btns.iter().find(|(_, o)| p.0 >= o.0 && p.0 < o.0 + cell && p.1 >= o.1 && p.1 < o.1 + cell).map(|b| b.0))
    }

    fn handles(sel: Rect) -> impl Iterator<Item = (i32, i32, P)> {
        let xs = [sel.l as f32, (sel.l + sel.r) as f32 / 2., sel.r as f32];
        let ys = [sel.t as f32, (sel.t + sel.b) as f32 / 2., sel.b as f32];
        (0..9).filter(|i| *i != 4).map(move |i| (i % 3 - 1, i / 3 - 1, (xs[i as usize % 3], ys[i as usize / 3])))
    }

    fn handle_at(&self, p: P) -> Option<(i32, i32)> {
        let reach = 8. * self.monitor(p).scale;
        Self::handles(self.sel?)
            .find(|h| (h.2.0 - p.0).abs() <= reach && (h.2.1 - p.1).abs() <= reach)
            .map(|h| (h.0, h.1))
    }

    /// Tỉ lệ của màn hình đang có con trỏ.
    pub fn mouse_scale(&self) -> f32 {
        self.monitor(self.mouse).scale
    }

    pub fn cursor(&self) -> Cursor {
        let p = self.mouse;
        let resize = |h: (i32, i32)| match h {
            (0, _) => Cursor::Ns,
            (_, 0) => Cursor::We,
            (a, b) if a == b => Cursor::Nwse,
            _ => Cursor::Nesw,
        };
        match self.drag {
            Drag::Resize(x, y, ..) => return resize((x, y)),
            Drag::MoveSel(..) | Drag::MoveShape { .. } => return Cursor::Move,
            Drag::Select(_) | Drag::Draw(_) | Drag::Erase { .. } => return Cursor::Cross,
            Drag::None => {}
        }
        let Some(sel) = self.sel else { return Cursor::Cross };
        if self.on_panel(p).is_some() {
            return Cursor::Arrow;
        }
        if let Some(h) = self.handle_at(p) {
            return resize(h);
        }
        if !sel.has(p) {
            return if self.shapes().is_empty() { Cursor::Cross } else { Cursor::Arrow };
        }
        match self.tool {
            Tool::Move => Cursor::Move,
            Tool::Text => Cursor::Text,
            _ => Cursor::Cross,
        }
    }

    /// Vị trí con trỏ nhập chữ, để đặt khung gõ của bộ gõ tiếng Việt.
    pub fn caret_pos(&self) -> Option<P> {
        let s = self.typing.as_ref()?;
        let Kind::Text(at, text) = &s.kind else { return None };
        let px = s.text_px();
        let last = text.rsplit(|&u| u == 10).next().unwrap_or(&[]);
        let row = text.iter().filter(|&&u| u == 10).count() as f32;
        Some((at.0 + text_width(last, px, true), at.1 + row * px * LINE_H))
    }

    // ---- Thao tác ----

    fn press(&mut self, b: Btn) -> Action {
        match b {
            Btn::Color(i) => {
                if self.tool == Tool::Marker { self.prefs.marker = i } else { self.prefs.color = i }
                if let Some(s) = &mut self.typing {
                    s.color = COLORS[i];
                }
                return Action::Redraw;
            }
            Btn::Size(i) if self.tool == Tool::Eraser => {
                self.prefs.eraser = ERASER[i];
                return Action::Redraw;
            }
            Btn::Size(i) => {
                self.prefs.size = i;
                if let Some(s) = &mut self.typing {
                    s.size = i;
                }
                return Action::Redraw;
            }
            Btn::Undo => return self.step(false),
            Btn::Close => return Action::Close,
            _ => {}
        }
        self.commit_text();
        match b {
            Btn::Tool(t) => self.tool = t,
            Btn::Redo => return self.step(true),
            Btn::Copy => return Action::Copy,
            Btn::Save => return Action::Save,
            _ => {}
        }
        Action::Redraw
    }

    pub fn mouse_down(&mut self, p: P) -> Action {
        self.mouse = p;
        match self.on_panel(p) {
            Some(Some(b)) => return self.press(b),
            Some(None) => return Action::None,
            None => {}
        }
        let Some(sel) = self.sel else {
            self.drag = Drag::Select(p);
            return Action::Redraw;
        };
        if let Some((x, y)) = self.handle_at(p) {
            self.commit_text();
            self.drag = Drag::Resize(x, y, p, sel);
            return Action::Redraw;
        }
        if !sel.has(p) {
            self.commit_text();
            if self.shapes().is_empty() {
                self.sel = None;
                self.drag = Drag::Select(p);
            }
            return Action::Redraw;
        }
        let kind = match self.tool {
            Tool::Move => {
                self.drag = match self.shapes().iter().rposition(|s| s.hit(p)) {
                    Some(index) => Drag::MoveShape { index, last: p, started: false },
                    None => Drag::MoveSel(p, sel),
                };
                return Action::Redraw;
            }
            Tool::Text => {
                let busy = self.typing.as_ref().is_some_and(|s| !s.is_empty());
                self.commit_text();
                if !busy {
                    let mut s = self.new_shape(Kind::Text(p, vec![]), p);
                    s.shift(0., -s.text_px() * LINE_H / 2.);
                    self.typing = Some(s);
                    self.caret = true;
                }
                return Action::Redraw;
            }
            Tool::Badge => {
                let max = self.shapes().iter().filter_map(|s| match s.kind {
                    Kind::Badge(_, n) => Some(n),
                    _ => None,
                });
                let n = max.max().unwrap_or(0) + 1;
                self.add(self.new_shape(Kind::Badge(p, n), p));
                return Action::Redraw;
            }
            Tool::Eraser => {
                let mut started = false;
                self.erase(p, p, &mut started);
                self.drag = Drag::Erase { last: p, started };
                return Action::Redraw;
            }
            Tool::Pen => Kind::Pen(vec![p]),
            Tool::Marker => Kind::Marker(vec![p]),
            Tool::Line => Kind::Line(p, p),
            Tool::Arrow => Kind::Arrow(p, p),
            Tool::Rect => Kind::Rect(p, p),
            Tool::Ellipse => Kind::Ellipse(p, p),
            Tool::Mosaic => Kind::Mosaic(p, p),
        };
        self.drag = Drag::Draw(self.new_shape(kind, p));
        Action::Redraw
    }

    pub fn mouse_move(&mut self, p: P, shift: bool) -> Action {
        let hover = self.on_panel(self.mouse);
        self.mouse = p;
        let (sw, sh) = (self.shot.w, self.shot.h);
        match &mut self.drag {
            Drag::None => {
                return if self.on_panel(p) != hover || self.tool == Tool::Eraser { Action::Redraw } else { Action::None };
            }
            Drag::Select(a) => {
                let (x, y, w, h) = span(*a, p);
                let (l, t) = ((x as i32).max(0), (y as i32).max(0));
                self.sel = Some(Rect { l, t, r: (x + w) as i32 + 1, b: (y + h) as i32 + 1 }).map(|r| Rect {
                    r: r.r.min(sw),
                    b: r.b.min(sh),
                    ..r
                });
            }
            Drag::MoveSel(a, o) => {
                let dx = ((p.0 - a.0) as i32).clamp(-o.l, sw - o.r);
                let dy = ((p.1 - a.1) as i32).clamp(-o.t, sh - o.b);
                self.sel = Some(Rect { l: o.l + dx, t: o.t + dy, r: o.r + dx, b: o.b + dy });
            }
            Drag::Resize(hx, hy, a, o) => {
                let (dx, dy) = ((p.0 - a.0) as i32, (p.1 - a.1) as i32);
                let axis = |h: i32, lo: i32, hi: i32, d: i32, max: i32| {
                    let (lo, hi) = (lo + if h < 0 { d } else { 0 }, hi + if h > 0 { d } else { 0 });
                    let (lo, hi) = (lo.min(hi).clamp(0, max - 1), lo.max(hi).clamp(0, max));
                    (lo, hi.max(lo + 1))
                };
                let (l, r) = axis(*hx, o.l, o.r, dx, sw);
                let (t, b) = axis(*hy, o.t, o.b, dy, sh);
                self.sel = Some(Rect { l, t, r, b });
            }
            Drag::Erase { last, started } => {
                let (from, mut on) = (*last, *started);
                self.erase(from, p, &mut on);
                self.drag = Drag::Erase { last: p, started: on };
            }
            Drag::Draw(s) => s.extend(p, shift),
            Drag::MoveShape { index, last, started } => {
                let (i, dx, dy) = (*index, p.0 - last.0, p.1 - last.1);
                let first = !std::mem::replace(started, true);
                *last = p;
                if first {
                    self.push_history(self.shapes().to_vec());
                }
                self.history[self.cur][i].shift(dx, dy);
                self.rebuild();
            }
        }
        Action::Redraw
    }

    pub fn mouse_up(&mut self, p: P) -> Action {
        self.mouse = p;
        match std::mem::replace(&mut self.drag, Drag::None) {
            Drag::None => return Action::None,
            // Bấm mà không kéo: lấy cả màn hình đó.
            Drag::Select(a) if (a.0 - p.0).abs() < 5. && (a.1 - p.1).abs() < 5. => {
                self.sel = Some(self.monitor(p).rect);
            }
            Drag::Draw(s) if !s.is_empty() => self.add(s),
            Drag::Erase { started: true, .. } => self.drop_erased(),
            _ => {}
        }
        Action::Redraw
    }

    pub fn right_click(&mut self) -> Action {
        if self.typing.take().is_some() {
            return Action::Redraw;
        }
        if self.sel.is_none() {
            return Action::Close;
        }
        if self.shapes().is_empty() {
            self.sel = None;
            self.drag = Drag::None;
        }
        Action::Redraw
    }

    pub fn key(&mut self, vk: u16, ctrl: bool, shift: bool) -> Action {
        const ENTER: u16 = 13;
        const ESC: u16 = 27;
        if !matches!(self.drag, Drag::None) && vk != ESC {
            return Action::None;
        }
        let typing = self.typing.is_some();
        match (vk, ctrl) {
            (ESC, _) if typing => {
                self.typing = None;
                return Action::Redraw;
            }
            (ESC, _) => return Action::Close,
            (ENTER, false) if typing => {
                if shift {
                    return self.char(10);
                }
                self.commit_text();
                return Action::Redraw;
            }
            _ => {}
        }
        let Some(sel) = self.sel else {
            if vk == b'A' as u16 && ctrl {
                self.sel = Some(self.monitor(self.mouse).rect);
                return Action::Redraw;
            }
            return Action::None;
        };
        let letter = u8::try_from(vk).unwrap_or(0);
        match (letter, ctrl) {
            (b'C', true) | (13, _) => self.press(Btn::Copy),
            (b'S', true) => self.press(Btn::Save),
            (b'Z', true) if !shift => self.step(false),
            (b'Z' | b'Y', true) => self.press(Btn::Redo),
            // Phím mũi tên: nhích vùng chọn từng điểm ảnh.
            (37..=40, false) if !typing => {
                let (dx, dy) = [(-1, 0), (0, -1), (1, 0), (0, 1)][letter as usize - 37];
                let r = Rect { l: sel.l + dx, t: sel.t + dy, r: sel.r + dx, b: sel.b + dy };
                if r.l >= 0 && r.t >= 0 && r.r <= self.shot.w && r.b <= self.shot.h {
                    self.sel = Some(r);
                }
                Action::Redraw
            }
            _ => Action::None,
        }
    }

    pub fn char(&mut self, unit: u16) -> Action {
        let Some(Shape { kind: Kind::Text(_, text), .. }) = &mut self.typing else { return Action::None };
        match unit {
            8 => {
                if text.pop().is_some_and(|u| (0xdc00..0xe000).contains(&u)) {
                    text.pop();
                }
            }
            10 | 32.. if unit != 127 => text.push(unit),
            _ => return Action::None,
        }
        self.caret = true;
        Action::Redraw
    }

    pub fn blink(&mut self) -> Action {
        self.caret = !self.caret;
        if self.typing.is_some() { Action::Redraw } else { Action::None }
    }

    pub fn result(&mut self) -> Option<Image> {
        self.commit_text();
        let s = self.sel?;
        let stride = self.canvas.w;
        let all = self.canvas.px();
        let mut px = Vec::with_capacity((s.w() * s.h()) as usize);
        for y in s.t..s.b {
            let row = &all[(y * stride + s.l) as usize..(y * stride + s.r) as usize];
            px.extend(row.iter().map(|p| p | 0xff00_0000));
        }
        Some(Image { w: s.w(), h: s.h(), px })
    }

    // ---- Vẽ ----

    pub fn paint(&mut self) {
        self.frame.blit(self.dim.dc, 0, 0, self.frame.w, self.frame.h);
        let Some(sel) = self.sel else {
            let g = Gfx::new(self.frame.dc);
            for m in &self.mons {
                let hint = "Kéo chuột để chọn vùng  ·  Bấm một cái để lấy cả màn hình  ·  Esc để thoát";
                let w = label_width(hint, m.scale);
                let x = (m.rect.l + m.rect.r) as f32 / 2. - w / 2.;
                label(&g, hint, x.round(), m.rect.t as f32 + 24. * m.scale, m.scale);
            }
            return;
        };
        self.frame.blit(self.canvas.dc, sel.l, sel.t, sel.w(), sel.h());
        if let Drag::Draw(s) = &self.drag {
            s.draw(&mut self.frame, Some(sel));
        }
        if let Some(s) = &self.typing {
            s.draw(&mut self.frame, Some(sel));
        }

        let g = Gfx::new(self.frame.dc);
        if let (Some(s), Some((x, y)), true) = (&self.typing, self.caret_pos(), self.caret) {
            let px = s.text_px();
            g.fill_rect(x.round() + 1., y + px * 0.15, (2. * s.scale).round(), px * 1.05, s.color);
        }

        let m = self.monitor((sel.l as f32, sel.t as f32));
        let k = m.scale;
        let (l, t) = (sel.l as f32, sel.t as f32);
        g.rect(l - 0.5, t - 0.5, sel.w() as f32 + 1., sel.h() as f32 + 1., ACCENT, 1.);
        for (_, _, p) in Self::handles(sel) {
            g.disc(p, 5. * k, 0xffffffff);
            g.disc(p, 4. * k, ACCENT);
        }
        let size = format!("{} × {}", sel.w(), sel.h());
        let above = t - 32. * k;
        label(&g, &size, l, if above < m.rect.t as f32 { t + 6. * k } else { above }, k);

        // Vòng tròn cho thấy đúng cỡ cục tẩy.
        let p = self.mouse;
        if self.tool == Tool::Eraser && sel.has(p) && self.on_panel(p).is_none() {
            let r = self.prefs.eraser * self.monitor(p).scale;
            g.ellipse(p.0 - r, p.1 - r, r * 2., r * 2., 0xffffffff, 3. * k);
            g.ellipse(p.0 - r, p.1 - r, r * 2., r * 2., DARK, 1.2 * k);
        }

        if let Some(panel) = self.panel() {
            self.paint_panel(&g, &panel);
        }
    }

    fn paint_panel(&self, g: &Gfx, t: &Panel) {
        let (k, cell) = (t.scale, CELL * t.scale);
        g.fill_rect(t.x - 1., t.y - 1., t.w + 2., t.h + 2., 0x60000000);
        g.fill_rect(t.x, t.y, t.w, t.h, 0xfff7f7f7);
        let hover = self.on_panel(self.mouse).flatten();
        for &(b, (x, y)) in &t.btns {
            let active = match b {
                Btn::Tool(tool) => tool == self.tool,
                Btn::Color(i) => i == self.color_index(),
                Btn::Size(i) if self.tool == Tool::Eraser => self.prefs.eraser == ERASER[i],
                Btn::Size(i) => i == self.prefs.size,
                _ => false,
            };
            let bg = match (b, active, hover == Some(b)) {
                (Btn::Copy, _, false) => 0xff1565c0,
                (Btn::Copy, _, true) => 0xff1e78d8,
                (_, true, _) => 0xffbbdefb,
                (_, _, true) => 0xffe1e5ea,
                _ => 0,
            };
            if bg != 0 {
                g.fill_rect(x + 1., y + 1., cell - 2., cell - 2., bg);
            }
            let enabled = match b {
                Btn::Undo => self.cur > 0 || self.typing.is_some(),
                Btn::Redo => self.cur + 1 < self.history.len(),
                _ => true,
            };
            icon(g, b, x + cell / 2., y + cell / 2., k, enabled);
        }
        if let Some(b) = hover
            && matches!(self.drag, Drag::None)
            && let Some(&(_, (x, _))) = t.btns.iter().find(|i| i.0 == b)
        {
            let s = tip(b);
            let x = x.min(t.bounds.r as f32 - label_width(s, k) - 4.).round();
            let below = t.y + t.h + 3. * k;
            let y = if below + 26. * k > t.bounds.b as f32 { t.y - 29. * k } else { below };
            label(g, s, x, y, k);
        }
    }
}

fn label_width(s: &str, k: f32) -> f32 {
    text_width(&s.encode_utf16().collect::<Vec<_>>(), 14. * k, false) + 14. * k
}

fn label(g: &Gfx, s: &str, x: f32, y: f32, k: f32) {
    let u: Vec<u16> = s.encode_utf16().collect();
    g.fill_rect(x, y, label_width(s, k).round(), 26. * k, LABEL_BG);
    g.text(&u, x + 7. * k, y + 3.5 * k, 14. * k, false, 0xffffffff);
}

fn tip(b: Btn) -> &'static str {
    match b {
        Btn::Tool(t) => match t {
            Tool::Move => "Di chuyển vùng chọn hoặc ghi chú",
            Tool::Pen => "Bút vẽ",
            Tool::Line => "Đường thẳng (giữ Shift: góc 45°)",
            Tool::Arrow => "Mũi tên (giữ Shift: góc 45°)",
            Tool::Rect => "Khung chữ nhật (giữ Shift: hình vuông)",
            Tool::Ellipse => "Hình elip (giữ Shift: hình tròn)",
            Tool::Marker => "Bút dạ quang",
            Tool::Text => "Gõ chữ (Enter: xong, Shift+Enter: xuống dòng)",
            Tool::Badge => "Đánh số thứ tự",
            Tool::Mosaic => "Che mờ thông tin",
            Tool::Eraser => "Cục tẩy: xóa ghi chú (lăn chuột để chỉnh to nhỏ)",
        },
        Btn::Undo => "Hoàn tác (Ctrl+Z)",
        Btn::Redo => "Làm lại (Ctrl+Y)",
        Btn::Copy => "Sao chép để dán vào chat (Enter hoặc Ctrl+C)",
        Btn::Save => "Lưu thành file (Ctrl+S)",
        Btn::Close => "Thoát (Esc)",
        Btn::Color(i) => ["Đỏ", "Cam", "Vàng", "Xanh lá", "Xanh dương", "Đen", "Trắng"][i],
        Btn::Size(i) => ["Nét mảnh", "Nét vừa", "Nét đậm"][i],
    }
}

/// Biểu tượng vẽ bằng nét, trong khung 24×24 quanh tâm (cx, cy).
fn icon(g: &Gfx, b: Btn, cx: f32, cy: f32, k: f32, enabled: bool) {
    let ink = if enabled { DARK } else { 0xffb8b8b8 };
    let q = |x: f32, y: f32| (cx + (x - 12.) * k, cy + (y - 12.) * k);
    let path = |pts: &[P], c: u32, w: f32| {
        let v: Vec<P> = pts.iter().map(|p| q(p.0, p.1)).collect();
        g.lines(&v, c, w * k);
    };
    let fill = |pts: &[P], c: u32| {
        let v: Vec<P> = pts.iter().map(|p| q(p.0, p.1)).collect();
        g.fill_poly(&v, c);
    };
    let frame = |x: f32, y: f32, w: f32, h: f32, c: u32, lw: f32| {
        let o = q(x, y);
        g.rect(o.0, o.1, w * k, h * k, c, lw * k);
    };
    let solid = |x: f32, y: f32, w: f32, h: f32, c: u32| {
        let o = q(x, y);
        g.fill_rect(o.0, o.1, w * k, h * k, c);
    };
    match b {
        Btn::Tool(Tool::Move) => {
            path(&[(12., 3.), (12., 21.)], ink, 1.8);
            path(&[(3., 12.), (21., 12.)], ink, 1.8);
            path(&[(9., 5.5), (12., 2.5), (15., 5.5)], ink, 1.8);
            path(&[(9., 18.5), (12., 21.5), (15., 18.5)], ink, 1.8);
            path(&[(5.5, 9.), (2.5, 12.), (5.5, 15.)], ink, 1.8);
            path(&[(18.5, 9.), (21.5, 12.), (18.5, 15.)], ink, 1.8);
        }
        Btn::Tool(Tool::Pen) => {
            path(&[(10., 14.), (18.5, 5.5)], ink, 4.5);
            fill(&[(3., 21.), (6.5, 13.5), (10.5, 17.5)], ink);
        }
        Btn::Tool(Tool::Line) => path(&[(4., 20.), (20., 4.)], ink, 1.8),
        Btn::Tool(Tool::Arrow) => g.arrow(q(4., 20.), q(20.5, 3.5), ink, 2.2 * k),
        Btn::Tool(Tool::Rect) => frame(2.5, 5., 19., 14., ink, 2.),
        Btn::Tool(Tool::Ellipse) => {
            let o = q(2., 5.);
            g.ellipse(o.0, o.1, 20. * k, 14. * k, ink, 2. * k);
        }
        Btn::Tool(Tool::Marker) => {
            solid(1.5, 15., 21., 6., 0xffffe05c);
            path(&[(12., 12.), (18.5, 4.5)], ink, 4.5);
            fill(&[(6., 17.5), (8.8, 11.), (12.8, 14.8)], ink);
        }
        Btn::Tool(Tool::Text) => g.text_center("Text", (cx, cy), 14. * k, true, ink),
        Btn::Tool(Tool::Badge) => {
            g.disc((cx, cy), 9.5 * k, ink);
            g.text_center("1", (cx, cy), 13. * k, true, 0xffffffff);
        }
        Btn::Tool(Tool::Mosaic) => {
            for i in 0..25 {
                let c = if i % 2 == 0 { ink } else { 0xffb5b5b5 };
                solid(2. + (i % 5) as f32 * 4., 2. + (i / 5) as f32 * 4., 4., 4., c);
            }
        }
        Btn::Tool(Tool::Eraser) => {
            path(&[(8., 20.), (3., 15.), (14., 4.), (21., 11.), (12., 20.), (8., 20.)], ink, 1.8);
            fill(&[(8., 20.), (3., 15.), (8.5, 9.5), (15.5, 16.5), (12., 20.)], ink);
            path(&[(8., 20.), (21., 20.)], ink, 1.8);
        }
        Btn::Undo | Btn::Redo => {
            let f = |x: f32| if b == Btn::Undo { x } else { 24. - x };
            path(&[(f(8.), 8.), (f(20.), 8.), (f(20.), 18.), (f(9.), 18.)], ink, 2.);
            fill(&[(f(2.5), 8.), (f(10.), 2.5), (f(10.), 13.5)], ink);
        }
        Btn::Copy => {
            let white = 0xffffffff;
            path(&[(7., 17.), (4., 17.), (4., 3.), (14., 3.), (14., 5.)], white, 1.8);
            frame(9., 7., 11., 14., white, 1.8);
        }
        Btn::Save => {
            path(&[(3., 3.), (17., 3.), (21., 7.), (21., 21.), (3., 21.), (3., 3.)], ink, 1.8);
            path(&[(7.5, 3.), (7.5, 8.5), (15.5, 8.5), (15.5, 3.)], ink, 1.8);
            path(&[(6.5, 21.), (6.5, 13.5), (17.5, 13.5), (17.5, 21.)], ink, 1.8);
        }
        Btn::Close => {
            path(&[(4., 4.), (20., 20.)], COLORS[0], 2.4);
            path(&[(20., 4.), (4., 20.)], COLORS[0], 2.4);
        }
        Btn::Color(i) => {
            g.disc((cx, cy), 10.5 * k, 0xff707070);
            g.disc((cx, cy), 9.5 * k, COLORS[i]);
        }
        Btn::Size(i) => {
            let half = 9.;
            path(&[(12. - half, 12.), (12. + half, 12.)], ink, [1.5, 4., 8.][i]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const W: i32 = 1300;
    const H: i32 = 800;

    /// Màn hình giả: nền xám, một bảng trắng có chữ.
    fn editor() -> Editor {
        crate::gfx::startup();
        let shot = Surface::new(W, H).unwrap();
        {
            let g = Gfx::new(shot.dc);
            g.fill_rect(0., 0., W as f32, H as f32, 0xffe9edf2);
            g.fill_rect(100., 100., 1100., 600., 0xffffffff);
            for i in 0..8 {
                let row = format!("#DH100{i}      Khách hàng {i}      0900 000 00{i}      2.490.000 đ      Lỗi thanh toán");
                g.text(&row.encode_utf16().collect::<Vec<_>>(), 130., 130. + i as f32 * 60., 20., false, DARK);
            }
        }
        let rect = Rect { l: 0, t: 0, r: W, b: H };
        Editor::new(shot, vec![Monitor { rect, scale: 1. }], Prefs::DEFAULT).unwrap()
    }

    fn drag(e: &mut Editor, a: P, b: P) {
        e.mouse_down(a);
        e.mouse_move(((a.0 + b.0) / 2., (a.1 + b.1) / 2.), false);
        e.mouse_move(b, false);
        e.mouse_up(b);
    }

    fn click(e: &mut Editor, p: P) -> Action {
        let a = e.mouse_down(p);
        e.mouse_up(p);
        a
    }

    fn press(e: &mut Editor, b: Btn) -> Action {
        let o = e.panel().unwrap().btns.iter().find(|i| i.0 == b).unwrap().1;
        click(e, (o.0 + 10., o.1 + 10.))
    }

    fn dump(e: &mut Editor, name: &str) {
        e.paint();
        let px = e.frame.px().iter().map(|p| p | 0xff00_0000).collect();
        std::fs::create_dir_all("target/shots").unwrap();
        assert!(Image { w: W, h: H, px }.save(&format!("target/shots/{name}.png")));
    }

    #[test]
    fn full_session() {
        let mut e = editor();
        dump(&mut e, "0-start");
        drag(&mut e, (110., 110.), (1189., 509.));
        assert_eq!(e.sel, Some(Rect { l: 110, t: 110, r: 1190, b: 510 }));

        press(&mut e, Btn::Tool(Tool::Mosaic));
        drag(&mut e, (380., 125.), (510., 480.));
        press(&mut e, Btn::Tool(Tool::Rect));
        drag(&mut e, (680., 180.), (840., 230.));
        press(&mut e, Btn::Tool(Tool::Arrow));
        drag(&mut e, (780., 360.), (765., 240.));
        press(&mut e, Btn::Tool(Tool::Badge));
        click(&mut e, (670., 180.));
        click(&mut e, (900., 180.));
        press(&mut e, Btn::Tool(Tool::Ellipse));
        drag(&mut e, (900., 250.), (1050., 330.));
        press(&mut e, Btn::Tool(Tool::Marker));
        drag(&mut e, (130., 325.), (330., 325.));
        press(&mut e, Btn::Tool(Tool::Pen));
        drag(&mut e, (950., 400.), (1050., 440.));
        press(&mut e, Btn::Tool(Tool::Text));
        click(&mut e, (690., 390.));
        for u in "Đơn này bị lỗix".encode_utf16() {
            e.char(u);
        }
        e.char(8);
        let o = e.panel().unwrap().btns.iter().find(|i| i.0 == Btn::Copy).unwrap().1;
        e.mouse_move((o.0 + 10., o.1 + 10.), false);
        dump(&mut e, "1-annotated");

        assert_eq!(e.key(b'C' as u16, true, false), Action::Copy);
        assert_eq!(e.shapes().len(), 9);
        let img = e.result().unwrap();
        assert_eq!((img.w, img.h, img.px.len()), (1080, 400, 1080 * 400));
        assert!(img.save("target/shots/2-result.png") && img.save("target/shots/2-result.jpg"));
    }

    #[test]
    fn undo_redo_and_move_shape() {
        let mut e = editor();
        drag(&mut e, (110., 110.), (1189., 509.));
        let clean = e.result().unwrap().px;
        press(&mut e, Btn::Tool(Tool::Badge));
        click(&mut e, (300., 300.));
        let drawn = e.result().unwrap().px;
        assert_ne!(clean, drawn);
        press(&mut e, Btn::Tool(Tool::Move));
        drag(&mut e, (300., 300.), (500., 400.));
        assert_ne!(e.result().unwrap().px, drawn);
        e.key(b'Z' as u16, true, false);
        assert_eq!(e.result().unwrap().px, drawn);
        e.key(b'Z' as u16, true, false);
        assert_eq!(e.result().unwrap().px, clean);
        e.key(b'Y' as u16, true, false);
        assert_eq!(e.result().unwrap().px, drawn);
    }

    #[test]
    fn eraser() {
        let mut e = editor();
        drag(&mut e, (110., 110.), (1189., 509.));
        let clean = e.result().unwrap().px;
        press(&mut e, Btn::Tool(Tool::Rect));
        drag(&mut e, (680., 180.), (840., 230.));
        press(&mut e, Btn::Tool(Tool::Mosaic));
        drag(&mut e, (380., 125.), (510., 480.));
        press(&mut e, Btn::Tool(Tool::Badge));
        click(&mut e, (900., 300.));
        let drawn = e.result().unwrap().px;

        // Tẩy chỗ trống: không đổi gì, không thêm bước hoàn tác.
        press(&mut e, Btn::Tool(Tool::Eraser));
        let steps = e.history.len();
        drag(&mut e, (1000., 400.), (1100., 450.));
        assert_eq!((e.history.len(), &e.result().unwrap().px), (steps, &drawn));

        // Tẩy một phần: ảnh gốc hiện lại đúng chỗ tẩy, phần khác giữ nguyên.
        drag(&mut e, (760., 180.), (760., 235.));
        let at = |px: &[u32], x: usize, y: usize| px[(y - 110) * 1080 + x - 110];
        let part = e.result().unwrap().px;
        assert_eq!(at(&part, 760, 180), at(&clean, 760, 180));
        assert_eq!(at(&part, 700, 180), at(&drawn, 700, 180));
        assert_ne!(at(&part, 700, 180), at(&clean, 700, 180));
        assert_eq!(e.shapes().len(), 3);
        dump(&mut e, "6-eraser");

        // Vết tẩy đi theo hình khi di chuyển.
        press(&mut e, Btn::Tool(Tool::Move));
        drag(&mut e, (700., 180.), (700., 280.));
        let moved = e.result().unwrap().px;
        assert_eq!(at(&moved, 760, 280), at(&clean, 760, 280));
        assert_ne!(at(&moved, 700, 280), at(&clean, 700, 280));
        e.key(b'Z' as u16, true, false);
        assert_eq!(e.result().unwrap().px, part);

        // Nút cỡ, lăn chuột và giới hạn.
        press(&mut e, Btn::Tool(Tool::Eraser));
        press(&mut e, Btn::Size(0));
        assert_eq!((e.prefs.eraser, e.prefs.size), (ERASER[0], 1));
        e.wheel(1.);
        assert!(e.prefs.eraser > ERASER[0]);
        e.wheel(-500.);
        assert_eq!(e.prefs.eraser, ERASER_MIN);
        for _ in 0..60 {
            e.wheel(1.);
        }
        assert_eq!(e.prefs.eraser, ERASER_MAX);

        // Tẩy sạch thì hình biến mất hẳn, số thứ tự dùng lại từ 1.
        click(&mut e, (900., 300.));
        assert_eq!(e.shapes().len(), 2);
        drag(&mut e, (445., 125.), (445., 480.));
        drag(&mut e, (680., 200.), (840., 200.));
        assert_eq!((e.shapes().len(), &e.result().unwrap().px), (0, &clean));
        for _ in 0..4 {
            e.key(b'Z' as u16, true, false);
        }
        assert_eq!(e.result().unwrap().px, drawn);
    }

    #[test]
    fn cuts_merge() {
        let mut c = Cuts::default();
        for x in [10., 40., 25., 25.] {
            c.add_disc((x, 5.), 8.);
        }
        assert_eq!(c.0[&5], vec![(2, 49)]);
        c.add_disc((100., 5.), 8.);
        assert_eq!(c.0[&5], vec![(2, 49), (92, 109)]);
        c.shift(-2, 3);
        assert!(c.has((0., 8.)) && !c.has((60., 8.)) && c.has((98., 8.)));
    }

    /// Chạy: cargo test --release -- --ignored --nocapture
    #[test]
    #[ignore = "đo tốc độ"]
    fn eraser_speed() {
        let mut e = editor();
        click(&mut e, (600., 600.));
        press(&mut e, Btn::Tool(Tool::Rect));
        for i in 0..20 {
            drag(&mut e, (50. + i as f32, 50.), (1200., 600. - i as f32));
        }
        press(&mut e, Btn::Tool(Tool::Eraser));
        e.wheel(500.);
        e.mouse_down((600., 300.));
        let mut worst = std::time::Duration::ZERO;
        let all = std::time::Instant::now();
        let mut n = 0;
        for i in 0..1500 {
            if all.elapsed().as_secs() >= 15 {
                break;
            }
            n += 1;
            let a = i as f32 * 0.01;
            let t = std::time::Instant::now();
            e.mouse_move((600. + 400. * a.cos(), 300. + 200. * (a * 1.3).sin()), false);
            e.paint();
            worst = worst.max(t.elapsed());
        }
        println!("{n} lần, trung bình {:?}, chậm nhất {worst:?}", all.elapsed() / n);
        e.mouse_up((600., 300.));
    }

    #[test]
    fn selection_edges() {
        let mut e = editor();
        // Kéo ngược, tới sát mép và vượt ra ngoài màn hình.
        drag(&mut e, (400., 400.), (-20., -5.));
        assert_eq!((e.sel.unwrap().l, e.sel.unwrap().t), (0, 0));
        drag(&mut e, (401., 401.), (5000., 5000.));
        assert_eq!((e.sel.unwrap().r, e.sel.unwrap().b), (W, H));
        dump(&mut e, "3-corner");
        // Kéo góc trên-trái qua góc đối diện.
        let s = e.sel.unwrap();
        drag(&mut e, (s.l as f32, s.t as f32), (3000., 3000.));
        assert!(e.sel.unwrap().w() >= 1 && e.sel.unwrap().h() >= 1);
        e.paint();
        // Bấm một cái: cả màn hình, thanh công cụ vẫn nằm trong màn hình.
        let mut e = editor();
        click(&mut e, (600., 600.));
        assert_eq!(e.sel, Some(Rect { l: 0, t: 0, r: W, b: H }));
        let t = e.panel().unwrap();
        assert!(t.y >= 0. && t.y + t.h <= H as f32);
        dump(&mut e, "4-full");
        assert_eq!(e.key(27, false, false), Action::Close);
    }

    #[test]
    fn mosaic_hides_content_even_outside_bounds() {
        let mut e = editor();
        drag(&mut e, (110., 110.), (1189., 509.));
        press(&mut e, Btn::Tool(Tool::Mosaic));
        drag(&mut e, (380., 125.), (2000., -50.));
        e.paint();
        e.result().unwrap();
    }
}
