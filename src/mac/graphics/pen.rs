use super::draw::{Canvas, Path, Rgba, State, Step};
use super::{font, Matrix, Point, Rect};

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
    corner: Point,
}

impl<'a> Pen<'a> {
    pub fn new(canvas: &'a Canvas, scale: f64) -> Pen<'a> {
        Pen::inside(canvas, State::default(), scale, Point { x: 0.0, y: 0.0 })
    }

    pub fn inside(canvas: &'a Canvas, mut state: State, scale: f64, corner: Point) -> Pen<'a> {
        state.matrix = Matrix {
            x: corner.x,
            y: corner.y,
            ..Matrix::scaled(scale, scale)
        };
        Pen {
            canvas,
            state,
            scale,
            corner,
        }
    }

    pub fn fill(&mut self, rect: Rect, round: f64, color: Rgba) {
        self.state.fill = color;
        self.state.fill(self.canvas, &Path::rounded(rect, round));
    }

    pub fn shape(&mut self, path: &Path, color: Rgba) {
        self.state.fill = color;
        self.state.fill(self.canvas, path);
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
            self.corner.x + x * self.scale,
            self.corner.y + y * self.scale,
            color,
        );
    }

    pub fn fitted(&self, size: f64, bold: bool, text: &str, most: f64) -> String {
        if self.width(size, bold, text) <= most {
            return text.into();
        }
        let mut letters: Vec<char> = text.chars().collect();
        while !letters.is_empty() {
            letters.pop();
            let shorter = letters.iter().collect::<String>().trim_end().to_string() + "…";
            if self.width(size, bold, &shorter) <= most {
                return shorter;
            }
        }
        String::new()
    }

    pub fn wrapped(&self, size: f64, text: &str, most: f64) -> Vec<String> {
        font::wrap(FONT, false, size * self.scale, text, most * self.scale)
    }
}
