use super::wall::HEAP;
use crate::mac::graphics::codec::{self, Pic};
use crate::mac::graphics::draw::{Canvas, Path, Step};
use crate::mac::graphics::pen::{mix, Pen, BACK, FULL};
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

struct Face {
    corners: [Point; 4],
    light: f64,
}

const ICON: f64 = 64.0;
const ROUND: f64 = 15.0;

fn faces() -> Vec<Face> {
    const EDGE: f64 = 8.6;
    const TOP_OF_THE_HEAP: Point = Point { x: 32.0, y: 12.4 };
    const SHAPES: [([[f64; 3]; 4], f64); 3] = [
        (
            [
                [0.0, 1.0, 0.0],
                [1.0, 1.0, 0.0],
                [1.0, 1.0, 1.0],
                [0.0, 1.0, 1.0],
            ],
            1.0,
        ),
        (
            [
                [0.0, 1.0, 1.0],
                [1.0, 1.0, 1.0],
                [1.0, 0.0, 1.0],
                [0.0, 0.0, 1.0],
            ],
            0.55,
        ),
        (
            [
                [1.0, 1.0, 1.0],
                [1.0, 1.0, 0.0],
                [1.0, 0.0, 0.0],
                [1.0, 0.0, 1.0],
            ],
            0.24,
        ),
    ];
    let seen = |[x, y, z]: [f64; 3]| Point {
        x: TOP_OF_THE_HEAP.x + (x - z) * EDGE * 0.866,
        y: TOP_OF_THE_HEAP.y + ((x + z) * 0.5 + 3.0 - y) * EDGE,
    };

    let mut heap = HEAP;
    heap.sort_by(|a, b| a.iter().sum::<f64>().total_cmp(&b.iter().sum()));
    let face = |block: &[f64; 3], corners: &[[f64; 3]; 4], light: f64, size: f64| {
        let middle: [f64; 3] = std::array::from_fn(|axis| {
            corners.iter().map(|corner| corner[axis]).sum::<f64>() / 4.0
        });
        let place = |corner: [f64; 3]| {
            seen(std::array::from_fn(|axis| {
                block[axis] + middle[axis] + (corner[axis] - middle[axis]) * size
            }))
        };
        Face {
            corners: corners.map(place),
            light,
        }
    };
    let mut faces = vec![];
    for block in &heap {
        for (corners, _) in &SHAPES {
            faces.push(face(block, corners, 0.0, 1.0));
        }
        for (corners, light) in &SHAPES {
            faces.push(face(block, corners, *light, 0.92));
        }
    }
    faces
}

pub fn icon(size: i32) -> Vec<u8> {
    codec::to_png(&drawn_icon(size))
}

pub fn logo(size: i32) -> Vec<u32> {
    drawn_icon(size).pixels
}

fn drawn_icon(size: i32) -> Pic {
    let mut picture = Pic::new(size, size);
    let canvas = Canvas::on_pixels(&mut picture.pixels, size, size);
    let mut pen = Pen::new(&canvas, size as f64 / ICON);
    let whole = Rect {
        x: 0.0,
        y: 0.0,
        w: ICON,
        h: ICON,
    };
    pen.fill(whole, ROUND, BACK);
    for face in faces() {
        let [first, rest @ ..] = face.corners;
        let steps = std::iter::once(Step::Move(first)).chain(rest.map(Step::Line));
        pen.shape(&Path(steps.collect()), mix(BACK, FULL, face.light));
    }
    drop(pen);
    picture
}

pub fn vector_icon() -> String {
    let color = |light: f64| {
        let level = (mix(BACK, FULL, light)[0] * 255.0).round() as u8;
        format!("#{level:02x}{level:02x}{level:02x}")
    };
    let faces: String = faces()
        .iter()
        .map(|face| {
            let corners = face
                .corners
                .map(|corner| format!("{:.2},{:.2}", corner.x, corner.y));
            let (corners, fill) = (corners.join(" "), color(face.light));
            format!("<polygon points=\"{corners}\" fill=\"{fill}\"/>\n")
        })
        .collect();
    format!(
        "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 {ICON} {ICON}\">\n\
         <rect width=\"{ICON}\" height=\"{ICON}\" rx=\"{ROUND}\" fill=\"{}\"/>\n{faces}</svg>\n",
        color(0.0)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_logo() {
        assert_eq!(faces().len(), 60);
        for face in faces() {
            for corner in face.corners {
                assert!((8.0..56.0).contains(&corner.x) && (8.0..56.0).contains(&corner.y));
            }
        }
        let vector = vector_icon();
        assert_eq!(vector.matches("<polygon").count(), 60);
        assert!(vector.starts_with("<svg ") && vector.ends_with("</svg>\n"));
        if let Ok(folder) = std::env::var("OUT") {
            std::fs::write(format!("{folder}/logo.svg"), vector).unwrap();
            for size in [16, 32, 48, 256] {
                std::fs::write(format!("{folder}/logo-{size}.png"), icon(size)).unwrap();
            }
        }
    }
}
