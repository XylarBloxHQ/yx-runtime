use crate::mac::graphics::codec::{self, Pic};
use crate::mac::graphics::draw::{Canvas, Path, Rgba, State, Step};
use crate::mac::graphics::{font, Matrix, Point, Rect};

pub const BACK: Rgba = gray(0.028);
pub const DARK: Rgba = gray(0.105);
pub const LINE: Rgba = gray(0.17);
pub const SOFT: Rgba = gray(0.56);
pub const TEXT: Rgba = gray(0.93);
pub const FULL: Rgba = gray(1.0);

const fn gray(level: f64) -> Rgba {
    [level, level, level, 1.0]
}

pub fn mix(from: Rgba, to: Rgba, part: f64) -> Rgba {
    std::array::from_fn(|i| from[i] + (to[i] - from[i]) * part)
}

const FONT: &str = "sans-serif";

pub struct Pen<'a> {
    canvas: &'a Canvas,
    pub state: State,
    scale: f64,
}

impl<'a> Pen<'a> {
    pub fn new(canvas: &'a Canvas, scale: f64) -> Pen<'a> {
        Pen {
            canvas,
            scale,
            state: State {
                matrix: Matrix::scaled(scale, scale),
                ..Default::default()
            },
        }
    }

    pub fn fill(&mut self, rect: Rect, round: f64, color: Rgba) {
        self.state.fill = color;
        self.state.fill(self.canvas, &Path::rounded(rect, round));
    }

    pub fn ring(&mut self, rect: Rect, round: f64, width: f64, color: Rgba) {
        self.state.stroke = color;
        self.state.width = width;
        self.state.stroke(self.canvas, &Path::rounded(rect, round));
    }

    pub fn line(&mut self, from: Point, to: Point, width: f64, color: Rgba) {
        self.state.stroke = color;
        self.state.width = width;
        self.state
            .stroke(self.canvas, &Path(vec![Step::Move(from), Step::Line(to)]));
    }

    pub fn clip(&mut self, path: &Path) {
        let canvas = self.canvas;
        self.state.clip(canvas, path);
    }

    pub fn width(&self, size: f64, bold: bool, text: &str) -> f64 {
        font::width(FONT, bold, size * self.scale, text) / self.scale
    }

    #[allow(clippy::too_many_arguments)]
    pub fn text(&self, x: f64, y: f64, at: f64, size: f64, bold: bool, text: &str, color: Rgba) {
        let x = x - self.width(size, bold, text) * at;
        font::draw(
            &self.state,
            self.canvas,
            FONT,
            bold,
            size * self.scale,
            text,
            x * self.scale,
            y * self.scale,
            color,
        );
    }

    pub fn wrapped(&self, size: f64, text: &str, most: f64) -> Vec<String> {
        font::wrap(FONT, false, size * self.scale, text, most * self.scale)
    }
}

pub fn ease(left: f64) -> f64 {
    let left = 1.0 - left.clamp(0.0, 1.0);
    1.0 - left * left * left
}

pub fn bounce(time: f64) -> f64 {
    let time = time.min(1.0);
    let hop = |from: f64, to: f64, height: f64| {
        let across = (time - from) / (to - from) * 2.0 - 1.0;
        1.0 - height * (1.0 - across * across)
    };
    if time < 0.62 {
        (time / 0.62).powi(2)
    } else if time < 0.87 {
        hop(0.62, 0.87, 0.06)
    } else {
        hop(0.87, 1.0, 0.015)
    }
}

pub const NAME: [[f64; 4]; 4] = [
    [0.0, 0.0, 0.5, 0.88],
    [0.9, 0.0, 0.33, 1.36],
    [1.32, 0.0, 2.14, 1.0],
    [2.14, 0.0, 1.32, 1.0],
];

pub const THICK: f64 = 0.25;

pub fn icon(size: i32) -> Vec<u8> {
    let mut picture = Pic::new(size, size);
    let canvas = Canvas::on_pixels(&mut picture.pixels, size, size);
    let mut pen = Pen::new(&canvas, size as f64 / 64.0);
    pen.fill(
        Rect {
            x: 2.0,
            y: 2.0,
            w: 60.0,
            h: 60.0,
        },
        15.0,
        BACK,
    );

    const X: f64 = 18.5;
    for [x0, y0, x1, y1] in NAME {
        let at = |x: f64, y: f64| Point {
            x: 32.0 + (x - 1.07) * X,
            y: 32.0 + (y - 0.64) * X,
        };
        let thick = THICK * X;
        pen.line(at(x0, y0), at(x1, y1), thick, FULL);
        for end in [at(x0, y0), at(x1, y1)] {
            pen.fill(
                Rect {
                    x: end.x - thick / 2.0,
                    y: end.y - thick / 2.0,
                    w: thick,
                    h: thick,
                },
                thick / 2.0,
                FULL,
            );
        }
    }
    drop(pen);
    codec::to_png(&picture)
}
