use crate::mac::graphics::codec::{self, Pic};
use crate::mac::graphics::draw::Canvas;
use crate::mac::graphics::pen::{Pen, BACK, FULL};
use crate::mac::graphics::{Point, Rect};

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
