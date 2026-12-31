use std::collections::HashMap;

pub mod cg;
pub mod codec;
pub mod draw;
pub mod font;
pub mod io;
pub mod pen;

#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Size {
    pub w: f64,
    pub h: f64,
}

#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Rect {
    pub fn has(&self, p: Point) -> bool {
        p.x >= self.x && p.y >= self.y && p.x < self.x + self.w && p.y < self.y + self.h
    }

    pub fn size(&self) -> Size {
        Size {
            w: self.w,
            h: self.h,
        }
    }

    pub fn origin(&self) -> Point {
        Point {
            x: self.x,
            y: self.y,
        }
    }

    pub fn inset(&self, x: f64, y: f64) -> Rect {
        Rect {
            x: self.x + x,
            y: self.y + y,
            w: self.w - 2.0 * x,
            h: self.h - 2.0 * y,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Matrix {
    pub a: f64,
    pub b: f64,
    pub c: f64,
    pub d: f64,
    pub x: f64,
    pub y: f64,
}

impl Matrix {
    pub const ONE: Matrix = Matrix {
        a: 1.0,
        b: 0.0,
        c: 0.0,
        d: 1.0,
        x: 0.0,
        y: 0.0,
    };

    pub fn apply(&self, point: Point) -> Point {
        Point {
            x: self.a * point.x + self.c * point.y + self.x,
            y: self.b * point.x + self.d * point.y + self.y,
        }
    }

    pub fn then(&self, matrix: &Matrix) -> Matrix {
        let m = self;
        Matrix {
            a: m.a * matrix.a + m.b * matrix.c,
            b: m.a * matrix.b + m.b * matrix.d,
            c: m.c * matrix.a + m.d * matrix.c,
            d: m.c * matrix.b + m.d * matrix.d,
            x: m.x * matrix.a + m.y * matrix.c + matrix.x,
            y: m.x * matrix.b + m.y * matrix.d + matrix.y,
        }
    }

    pub fn scale(&self) -> f64 {
        (self.a * self.d - self.b * self.c).abs().sqrt()
    }

    pub fn inverse(&self) -> Option<Matrix> {
        let matrix = self;
        let d = matrix.a * matrix.d - matrix.b * matrix.c;
        if d == 0.0 {
            return None;
        }
        Some(Matrix {
            a: matrix.d / d,
            b: -matrix.b / d,
            c: -matrix.c / d,
            d: matrix.a / d,
            x: (matrix.c * matrix.y - matrix.d * matrix.x) / d,
            y: (matrix.b * matrix.x - matrix.a * matrix.y) / d,
        })
    }

    pub fn moved(x: f64, y: f64) -> Matrix {
        Matrix {
            x,
            y,
            ..Matrix::ONE
        }
    }

    pub fn scaled(a: f64, d: f64) -> Matrix {
        Matrix {
            a,
            d,
            ..Matrix::ONE
        }
    }
}

pub fn list(map: &mut HashMap<&'static str, usize>) {
    cg::list(map);
    cg::constants(map);
    io::list(map);
}

pub fn register() {
    cg::register();
    io::setup();
}
