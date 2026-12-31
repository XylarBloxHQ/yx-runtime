use std::rc::Rc;

use super::{Matrix, Point, Rect};

pub type Rgba = [f64; 4];

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Step {
    Move(Point),
    Line(Point),
    Curve(Point, Point, Point),
    Close,
}

#[derive(Clone, Default, Debug)]
pub struct Path(pub Vec<Step>);

impl Path {
    pub fn rect(rect: Rect) -> Path {
        let (x, y, a, b) = (rect.x, rect.y, rect.x + rect.w, rect.y + rect.h);
        let p = |x, y| Point { x, y };
        Path(vec![
            Step::Move(p(x, y)),
            Step::Line(p(a, y)),
            Step::Line(p(a, b)),
            Step::Line(p(x, b)),
            Step::Close,
        ])
    }

    pub fn rounded(rect: Rect, c: f64) -> Path {
        let c = c.min(rect.w / 2.0).min(rect.h / 2.0);
        if c <= 0.0 {
            return Path::rect(rect);
        }
        let k = c * 0.4477;
        let (x, y, a, b) = (rect.x, rect.y, rect.x + rect.w, rect.y + rect.h);
        let p = |x, y| Point { x, y };
        Path(vec![
            Step::Move(p(x + c, y)),
            Step::Line(p(a - c, y)),
            Step::Curve(p(a - k, y), p(a, y + k), p(a, y + c)),
            Step::Line(p(a, b - c)),
            Step::Curve(p(a, b - k), p(a - k, b), p(a - c, b)),
            Step::Line(p(x + c, b)),
            Step::Curve(p(x + k, b), p(x, b - k), p(x, b - c)),
            Step::Line(p(x, y + c)),
            Step::Curve(p(x, y + k), p(x + k, y), p(x + c, y)),
            Step::Close,
        ])
    }

    pub fn oval(rect: Rect) -> Path {
        let k = 0.2239;
        let (x, y, a, b, mx, my) = (
            rect.x,
            rect.y,
            rect.x + rect.w,
            rect.y + rect.h,
            rect.x + rect.w / 2.0,
            rect.y + rect.h / 2.0,
        );
        let (kx, ky) = (rect.w * k, rect.h * k);
        let p = |x, y| Point { x, y };
        Path(vec![
            Step::Move(p(a, my)),
            Step::Curve(p(a, b - ky), p(a - kx, b), p(mx, b)),
            Step::Curve(p(x + kx, b), p(x, b - ky), p(x, my)),
            Step::Curve(p(x, y + ky), p(x + kx, y), p(mx, y)),
            Step::Curve(p(a - kx, y), p(a, y + ky), p(a, my)),
            Step::Close,
        ])
    }

    fn lines(&self, matrix: &Matrix) -> Vec<(Vec<Point>, bool)> {
        let mut out: Vec<(Vec<Point>, bool)> = vec![];
        let mut start = Point::default();
        for step in &self.0 {
            match *step {
                Step::Move(point) => {
                    start = matrix.apply(point);
                    out.push((vec![start], false));
                }
                Step::Line(p) => {
                    if out.is_empty() {
                        out.push((vec![start], false));
                    }
                    out.last_mut().unwrap().0.push(matrix.apply(p));
                }
                Step::Curve(point, b, c) => {
                    if out.is_empty() {
                        out.push((vec![start], false));
                    }
                    let points = &mut out.last_mut().unwrap().0;
                    let o = *points.last().unwrap();
                    let (a, b, c) = (matrix.apply(point), matrix.apply(b), matrix.apply(c));
                    let len = (a.x - o.x).abs()
                        + (a.y - o.y).abs()
                        + (b.x - a.x).abs()
                        + (b.y - a.y).abs()
                        + (c.x - b.x).abs()
                        + (c.y - b.y).abs();
                    let n = (len.sqrt() as usize * 2).clamp(4, 96);
                    for i in 1..=n {
                        let time = i as f64 / n as f64;
                        let u = 1.0 - time;
                        let f = |o: f64, a: f64, b: f64, c: f64| {
                            u * u * u * o
                                + 3.0 * u * u * time * a
                                + 3.0 * u * time * time * b
                                + time * time * time * c
                        };
                        points.push(Point {
                            x: f(o.x, a.x, b.x, c.x),
                            y: f(o.y, a.y, b.y, c.y),
                        });
                    }
                }
                Step::Close => {
                    if let Some(last) = out.last_mut() {
                        last.1 = true;
                        let point = last.0[0];
                        if last.0.last() != Some(&point) {
                            last.0.push(point);
                        }
                        start = point;
                    }
                }
            }
        }
        out
    }
}

pub struct Cover {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub values: Vec<f32>,
}

fn cover(polys: &[Vec<Point>], even: bool, w: i32, h: i32) -> Option<Cover> {
    let pts = || polys.iter().flatten();
    let lim = |v: f64, m: i32| (v.clamp(0.0, m as f64)) as i32;
    let (x0, y0) = (
        lim(pts().map(|p| p.x).fold(f64::MAX, f64::min).floor(), w),
        lim(pts().map(|p| p.y).fold(f64::MAX, f64::min).floor(), h),
    );
    let (x1, y1) = (
        lim(pts().map(|p| p.x).fold(f64::MIN, f64::max).ceil(), w),
        lim(pts().map(|p| p.y).fold(f64::MIN, f64::max).ceil(), h),
    );
    let (cw, ch) = (x1 - x0, y1 - y0);
    if cw <= 0 || ch <= 0 {
        return None;
    }
    let row = cw as usize + 2;
    let mut a = vec![0f32; row * ch as usize];
    for poly in polys {
        for index in 0..poly.len() {
            let (point, q) = (poly[index], poly[(index + 1) % poly.len()]);
            if point.y == q.y {
                continue;
            }
            let (dir, p, q) = if point.y < q.y {
                (1.0, point, q)
            } else {
                (-1.0, q, point)
            };
            let slope = (q.x - p.x) / (q.y - p.y);
            let (top, end) = (p.y.max(y0 as f64), q.y.min(y1 as f64));
            let mut y = top;
            while y < end {
                let r = y.floor();
                let next = (r + 1.0).min(end);
                let dy = next - y;
                let (xa, xb) = (
                    p.x + (y - p.y) * slope - x0 as f64,
                    p.x + (next - p.y) * slope - x0 as f64,
                );
                let (xa, xb) = (
                    xa.min(xb).clamp(0.0, cw as f64),
                    xa.max(xb).clamp(0.0, cw as f64),
                );
                let base = (r as i32 - y0) as usize * row;
                let (ia, ib) = (xa.floor() as usize, xb.ceil() as usize);
                if ib <= ia + 1 {
                    let mid = (xa + xb) / 2.0 - ia as f64;
                    a[base + ia] += (dir * dy * (1.0 - mid)) as f32;
                    a[base + ia + 1] += (dir * dy * mid) as f32;
                } else {
                    let s = 1.0 / (xb - xa);
                    let mut before = 0.0;
                    for i in ia..ib {
                        let (l, r) = ((i as f64).max(xa) - xa, (i as f64 + 1.0).min(xb) - xa);
                        let full = (r * r - l * l) * s / 2.0 + (i as f64 + 1.0 - xb).max(0.0);
                        a[base + i] += (dir * dy * (full - before)) as f32;
                        before = full;
                    }
                    a[base + ib] += (dir * dy * (1.0 - before)) as f32;
                }
                y = next;
            }
        }
    }
    let values = raster_coverage(a, cw as usize, ch as usize, even);
    Some(Cover {
        x: x0,
        y: y0,
        w: cw,
        h: ch,
        values,
    })
}

#[cfg(feature = "experimental-blood-raster")]
unsafe extern "C" {
    fn yx_blood_cover(
        deltas: *const f32,
        delta_count: usize,
        coverage: *mut f32,
        coverage_count: usize,
        width: u64,
    ) -> i32;
}

#[cfg(feature = "experimental-blood-raster")]
fn blood_coverage(deltas: &mut Vec<f32>, width: usize, pixels: usize) -> bool {
    thread_local! {
        static SCRATCH: std::cell::RefCell<Vec<f32>> = const { std::cell::RefCell::new(Vec::new()) };
    }
    SCRATCH.with(|scratch| {
        let mut output = scratch.borrow_mut();
        output.resize(pixels, 0.0);
        let status = unsafe {
            yx_blood_cover(
                deltas.as_ptr(),
                deltas.len(),
                output.as_mut_ptr(),
                output.len(),
                width as u64,
            )
        };
        if status == 1 {
            std::mem::swap(deltas, &mut *output);
        }
        status == 1
    })
}

fn raster_coverage(mut deltas: Vec<f32>, width: usize, height: usize, even: bool) -> Vec<f32> {
    #[cfg(feature = "experimental-blood-raster")]
    {
        const MIN_BLOOD_PIXELS: usize = 4096;
        const MAX_BLOOD_PIXELS: usize = 4 * 1024 * 1024;
        let pixels = width * height;
        if !even
            && height >= 4
            && (MIN_BLOOD_PIXELS..=MAX_BLOOD_PIXELS).contains(&pixels)
            && blood_coverage(&mut deltas, width, pixels)
        {
            return deltas;
        }
    }

    let stride = width + 2;
    for y in 0..height {
        let mut sum = 0.0_f32;
        for x in 0..width {
            sum += deltas[y * stride + x];
            let opacity = sum.abs();
            deltas[y * width + x] = if even {
                let folded = opacity % 2.0;
                if folded > 1.0 {
                    2.0 - folded
                } else {
                    folded
                }
            } else {
                opacity.min(1.0)
            };
        }
    }
    deltas.truncate(width * height);
    deltas
}

pub struct Canvas {
    pub pixels: *mut u8,
    pub w: i32,
    pub h: i32,
    pub stride: usize,
    pub order: [u8; 4],
    pub size: usize,
}

impl Canvas {
    pub fn on_pixels(px: &mut [u32], w: i32, h: i32) -> Canvas {
        assert!(px.len() >= (w * h) as usize);
        Canvas {
            pixels: px.as_mut_ptr() as *mut u8,
            w,
            h,
            stride: w as usize * 4,
            order: [2, 1, 0, 3],
            size: 4,
        }
    }

    fn paint_opaque_spans(&self, cover: &Cover, color: [f32; 4], copy: bool) -> bool {
        if self.size != 4
            || self.order != [2, 1, 0, 3]
            || !self.pixels.cast::<u32>().is_aligned()
            || self.stride % size_of::<u32>() != 0
            || (!copy && color[3] != 1.0)
        {
            return false;
        }

        let byte = |index: usize| (color[index] * 255.0 + 0.5).min(255.0) as u8;
        let pixel = u32::from_ne_bytes([byte(2), byte(1), byte(0), byte(3)]);
        for (row_index, row) in cover.values.chunks_exact(cover.w as usize).enumerate() {
            let y = cover.y + row_index as i32;
            let mut x = 0;
            while let Some(&opacity) = row.get(x) {
                let left = cover.x + x as i32;
                if opacity == 1.0 {
                    let count = 1 + row[x + 1..]
                        .iter()
                        .take_while(|&&value| value == 1.0)
                        .count();
                    let offset = y as usize * self.stride + left as usize * size_of::<u32>();
                    unsafe {
                        let start = self.pixels.add(offset).cast::<u32>();
                        std::slice::from_raw_parts_mut(start, count).fill(pixel);
                    }
                    x += count;
                } else {
                    if opacity > 0.002 {
                        self.blend(left, y, color, opacity, copy);
                    }
                    x += 1;
                }
            }
        }
        true
    }

    #[inline]
    fn blend(&self, x: i32, y: i32, c: [f32; 4], a: f32, copy: bool) {
        unsafe {
            let pixels = self
                .pixels
                .add(y as usize * self.stride + x as usize * self.size);
            let keep = if copy { 1.0 - a } else { 1.0 - c[3] * a };
            if self.size == 1 {
                let value = if self.order[3] == 0 {
                    c[3]
                } else {
                    c[0] * 0.299 + c[1] * 0.587 + c[2] * 0.114
                };
                *pixels = (*pixels as f32 * keep + value * a * 255.0 + 0.5) as u8;
                return;
            }
            for (index, value) in c.iter().enumerate() {
                let o = self.order[index];
                if o < 4 {
                    let q = pixels.add(o as usize);
                    *q = (*q as f32 * keep + value * a * 255.0 + 0.5).min(255.0) as u8;
                }
            }
        }
    }
}

#[derive(Clone)]
pub struct State {
    pub matrix: Matrix,
    pub fill: Rgba,
    pub stroke: Rgba,
    pub alpha: f64,
    pub width: f64,
    pub clip: Option<Rc<Cover>>,
    pub copy: bool,
    pub even: bool,
}

impl Default for State {
    fn default() -> State {
        State {
            matrix: Matrix::ONE,
            fill: [0.0, 0.0, 0.0, 1.0],
            stroke: [0.0, 0.0, 0.0, 1.0],
            alpha: 1.0,
            width: 1.0,
            clip: None,
            copy: false,
            even: false,
        }
    }
}

fn multiplied(rgba: Rgba, alpha: f64) -> [f32; 4] {
    let a = rgba[3] * alpha;
    [
        (rgba[0] * a) as f32,
        (rgba[1] * a) as f32,
        (rgba[2] * a) as f32,
        a as f32,
    ]
}

impl State {
    fn clipped(&self, x: i32, y: i32) -> f32 {
        match &self.clip {
            None => 1.0,
            Some(clip) => {
                if x < clip.x || y < clip.y || x >= clip.x + clip.w || y >= clip.y + clip.h {
                    0.0
                } else {
                    clip.values[((y - clip.y) * clip.w + x - clip.x) as usize]
                }
            }
        }
    }

    fn paint(&self, canvas: &Canvas, cover: Option<Cover>, color: Rgba) {
        let Some(c) = cover else { return };
        let color = multiplied(color, self.alpha);
        if self.clip.is_none() && canvas.paint_opaque_spans(&c, color, self.copy) {
            return;
        }
        for y in 0..c.h {
            for x in 0..c.w {
                let value = c.values[(y * c.w + x) as usize];
                if value > 0.002 {
                    let a = value * self.clipped(x + c.x, y + c.y);
                    if a > 0.002 {
                        canvas.blend(x + c.x, y + c.y, color, a, self.copy);
                    }
                }
            }
        }
    }

    pub fn fill(&self, t: &Canvas, p: &Path) {
        let l: Vec<_> = p.lines(&self.matrix).into_iter().map(|l| l.0).collect();
        self.paint(t, cover(&l, self.even, t.w, t.h), self.fill);
    }

    pub fn stroke(&self, canvas: &Canvas, path: &Path) {
        let r = (self.width * self.matrix.scale() / 2.0).max(0.5);
        let mut points = vec![];
        let quad = |point: Point, b: Point, list: &mut Vec<Vec<Point>>| {
            let (dx, dy) = (b.x - point.x, b.y - point.y);
            let n = dx.hypot(dy);
            if n == 0.0 {
                return;
            }
            let (nx, ny) = (-dy / n * r, dx / n * r);
            list.push(vec![
                Point {
                    x: point.x + nx,
                    y: point.y + ny,
                },
                Point {
                    x: b.x + nx,
                    y: b.y + ny,
                },
                Point {
                    x: b.x - nx,
                    y: b.y - ny,
                },
                Point {
                    x: point.x - nx,
                    y: point.y - ny,
                },
            ]);
        };

        for (p, closed) in path.lines(&self.matrix) {
            for w in p.windows(2) {
                quad(w[0], w[1], &mut points);
            }
            if r > 0.8 {
                let count = p.len();
                for (i, point) in p.iter().enumerate() {
                    if closed || i > 0 && i + 1 < count {
                        points.push(
                            (0..12)
                                .map(|k| {
                                    let a = -(k as f64) * std::f64::consts::TAU / 12.0;
                                    Point {
                                        x: point.x + r * a.cos(),
                                        y: point.y + r * a.sin(),
                                    }
                                })
                                .collect(),
                        );
                    }
                }
            }
        }
        self.paint(
            canvas,
            cover(&points, false, canvas.w, canvas.h),
            self.stroke,
        );
    }

    pub fn clip(&mut self, canvas: &Canvas, path: &Path) {
        let points: Vec<_> = path.lines(&self.matrix).into_iter().map(|l| l.0).collect();
        let mut c = cover(&points, self.even, canvas.w, canvas.h).unwrap_or(Cover {
            x: 0,
            y: 0,
            w: 0,
            h: 0,
            values: vec![],
        });
        if self.clip.is_some() {
            for y in 0..c.h {
                for x in 0..c.w {
                    c.values[(y * c.w + x) as usize] *= self.clipped(x + c.x, y + c.y);
                }
            }
        }
        self.clip = Some(Rc::new(c));
    }

    pub fn image(&self, canvas: &Canvas, px: &[u32], iw: i32, ih: i32, rect: Rect, up: bool) {
        if iw <= 0 || ih <= 0 {
            return;
        }
        let Some(c) = cover(
            &Path::rect(rect)
                .lines(&self.matrix)
                .into_iter()
                .map(|l| l.0)
                .collect::<Vec<_>>(),
            false,
            canvas.w,
            canvas.h,
        ) else {
            return;
        };
        let Some(inv) = self.matrix.inverse() else {
            return;
        };
        let (sx, sy) = (iw as f64 / rect.w, ih as f64 / rect.h);

        let step = self.matrix.scale().recip();
        let count = ((sx.abs() * step).max(sy.abs() * step).ceil() as i32).clamp(1, 8);
        let get = |x: i32, y: i32| {
            let p = px[(y.clamp(0, ih - 1) * iw + x.clamp(0, iw - 1)) as usize];
            [
                (p >> 16 & 255) as f32,
                (p >> 8 & 255) as f32,
                (p & 255) as f32,
                (p >> 24) as f32,
            ]
        };
        for y in 0..c.h {
            for x in 0..c.w {
                let a = c.values[(y * c.w + x) as usize] * self.clipped(x + c.x, y + c.y);
                if a <= 0.002 {
                    continue;
                }
                let mut s = [0f32; 4];
                for j in 0..count {
                    for i in 0..count {
                        let point = inv.apply(Point {
                            x: (x + c.x) as f64 + (i as f64 + 0.5) / count as f64,
                            y: (y + c.y) as f64 + (j as f64 + 0.5) / count as f64,
                        });
                        let value = (point.y - rect.y) * sy;
                        let (u, v) = (
                            (point.x - rect.x) * sx - 0.5,
                            if up { ih as f64 - value } else { value } - 0.5,
                        );
                        let (fu, fv) = ((u - u.floor()) as f32, (v - v.floor()) as f32);
                        let (u, v) = (u.floor() as i32, v.floor() as i32);
                        if fu < 0.004 && fv < 0.004 {
                            let q = get(u, v);
                            for k in 0..4 {
                                s[k] += q[k];
                            }
                        } else {
                            let (q, w, e, r) =
                                (get(u, v), get(u + 1, v), get(u, v + 1), get(u + 1, v + 1));
                            for k in 0..4 {
                                s[k] += (q[k] * (1.0 - fu) + w[k] * fu) * (1.0 - fv)
                                    + (e[k] * (1.0 - fu) + r[k] * fu) * fv;
                            }
                        }
                    }
                }
                let f = self.alpha as f32 / (255.0 * (count * count) as f32);
                canvas.blend(x + c.x, y + c.y, s.map(|v| v * f), a, self.copy);
            }
        }
    }

    pub fn mask(
        &self,
        canvas: &Canvas,
        bytes: &[u8],
        mw: i32,
        mh: i32,
        stride: usize,
        at: (i32, i32),
        color: Rgba,
    ) {
        let color = multiplied(color, self.alpha);
        for y in 0..mh {
            for x in 0..mw {
                let value = bytes[y as usize * stride + x as usize];
                let (dx, dy) = (at.0 + x, at.1 + y);
                if value > 0 && dx >= 0 && dy >= 0 && dx < canvas.w && dy < canvas.h {
                    let a = value as f32 / 255.0 * self.clipped(dx, dy);
                    if a > 0.0 {
                        canvas.blend(dx, dy, color, a, false);
                    }
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coverage_resets_each_row_and_preserves_both_fill_rules() {
        let deltas = vec![0.25, 1.0, -2.0, 9.0, 9.0, 0.5, 1.0, 0.5, 9.0, 9.0];
        assert_eq!(
            raster_coverage(deltas.clone(), 3, 2, false),
            [0.25, 1.0, 0.75, 0.5, 1.0, 1.0]
        );
        assert_eq!(
            raster_coverage(deltas, 3, 2, true),
            [0.25, 0.75, 0.75, 0.5, 0.5, 0.0]
        );
    }

    #[cfg(feature = "experimental-blood-raster")]
    #[test]
    fn blood_exports_the_matching_coverage_kernel() {
        let deltas = [0.25, 1.0, -2.0, 9.0, 9.0, 0.5, 1.0, 0.5, 9.0, 9.0];
        let mut coverage = [0.0; 6];
        let status = unsafe {
            yx_blood_cover(
                deltas.as_ptr(),
                deltas.len(),
                coverage.as_mut_ptr(),
                coverage.len(),
                3,
            )
        };
        assert_eq!(status, 1);
        assert_eq!(coverage, [0.25, 1.0, 0.75, 0.5, 1.0, 1.0]);
    }

    #[test]
    fn opaque_spans_match_scalar_blending_at_the_edges() {
        let coverage = Cover {
            x: 1,
            y: 1,
            w: 6,
            h: 2,
            values: vec![
                0.0, 0.001, 0.25, 1.0, 1.0, 1.0, 1.0, 0.75, 0.0, 1.0, 1.0, 0.5,
            ],
        };
        for (copy, color) in [(false, [0.2, 0.65, 0.3, 1.0]), (true, [0.1, 0.4, 0.3, 0.5])] {
            let mut fast_pixels = [0x88331577; 40];
            let mut scalar_pixels = fast_pixels;
            let fast = Canvas::on_pixels(&mut fast_pixels, 8, 5);
            let scalar = Canvas::on_pixels(&mut scalar_pixels, 8, 5);
            assert!(fast.paint_opaque_spans(&coverage, color, copy));
            for y in 0..coverage.h {
                for x in 0..coverage.w {
                    let alpha = coverage.values[(y * coverage.w + x) as usize];
                    if alpha > 0.002 {
                        scalar.blend(coverage.x + x, coverage.y + y, color, alpha, copy);
                    }
                }
            }
            assert_eq!(fast_pixels, scalar_pixels);
        }
    }

    #[cfg(feature = "experimental-blood-raster")]
    #[test]
    fn interleaved_blood_rows_and_the_tail_match_rust() {
        let (width, height) = (129, 35);
        let mut deltas: Vec<_> = (0..(width + 2) * height)
            .map(|index| (index as i32 % 17 - 8) as f32 / 9.0)
            .collect();
        let expected: Vec<_> = deltas
            .chunks_exact(width + 2)
            .flat_map(|row| {
                row[..width].iter().scan(0.0_f32, |sum, &delta| {
                    *sum += delta;
                    Some(sum.abs().min(1.0))
                })
            })
            .collect();
        assert!(blood_coverage(&mut deltas, width, width * height));
        assert_eq!(deltas, expected);
    }

    #[test]
    fn shapes() {
        let mut px = vec![0u32; 100 * 100];
        let t = Canvas::on_pixels(&mut px, 100, 100);
        let mut s = State {
            fill: [1.0, 0.0, 0.0, 1.0],
            ..Default::default()
        };
        let sum = |px: &[u32]| px.iter().map(|p| (p >> 24) as f64 / 255.0).sum::<f64>();
        s.fill(
            &t,
            &Path::rect(Rect {
                x: 10.25,
                y: 10.5,
                w: 20.5,
                h: 10.0,
            }),
        );
        assert!((sum(&px) - 205.0).abs() < 1.0, "{}", sum(&px));
        assert_eq!(px[15 * 100 + 15], 0xffff0000);
        assert_eq!(px[10 * 100 + 15] >> 24, 128);
        assert_eq!(px[15 * 100 + 10] >> 24, 191);
        px.fill(0);
        s.fill(
            &t,
            &Path::oval(Rect {
                x: 20.0,
                y: 20.0,
                w: 60.0,
                h: 60.0,
            }),
        );
        assert!(
            (sum(&px) - std::f64::consts::PI * 900.0).abs() < 6.0,
            "{}",
            sum(&px)
        );

        px.fill(0);
        let tri = |a: (f64, f64), b: (f64, f64), c: (f64, f64)| {
            Path(
                [a, b, c]
                    .iter()
                    .enumerate()
                    .map(|(i, p)| {
                        let p = Point { x: p.0, y: p.1 };
                        if i == 0 {
                            Step::Move(p)
                        } else {
                            Step::Line(p)
                        }
                    })
                    .collect(),
            )
        };
        s.fill(&t, &tri((5.3, 5.1), (95.2, 9.7), (50.0, 12.9)));
        let area = ((95.2 - 5.3) * (12.9 - 5.1) - (50.0 - 5.3) * (9.7 - 5.1)) / 2.0;
        assert!((sum(&px) - area).abs() < 2.0, "{} {area}", sum(&px));
        px.fill(0);
        s.stroke = [0.0, 0.0, 1.0, 1.0];
        s.width = 4.0;
        s.stroke(
            &t,
            &Path::rect(Rect {
                x: 20.0,
                y: 20.0,
                w: 40.0,
                h: 40.0,
            }),
        );
        assert_eq!(px[20 * 100 + 40], 0xff0000ff);
        assert_eq!(px[40 * 100 + 40], 0);
        px.fill(0);
        s.clip(
            &t,
            &Path::rect(Rect {
                x: 0.0,
                y: 0.0,
                w: 50.0,
                h: 100.0,
            }),
        );
        s.fill(
            &t,
            &Path::rect(Rect {
                x: 40.0,
                y: 0.0,
                w: 20.0,
                h: 10.0,
            }),
        );
        assert!((sum(&px) - 100.0).abs() < 0.5);
        px.fill(0);
        let s = State::default();
        s.image(
            &t,
            &[0xffff0000, 0xff00ff00, 0xff0000ff, 0xffffffff],
            2,
            2,
            Rect {
                x: 0.0,
                y: 0.0,
                w: 100.0,
                h: 100.0,
            },
            false,
        );
        assert_eq!(px[0], 0xffff0000);
        assert_eq!(px[99], 0xff00ff00);
        assert_eq!(px[99 * 100], 0xff0000ff);
    }
}
