use super::wall::HEAP;
use crate::graphics::codec::{self, Pic};
use crate::graphics::draw::{Canvas, Path, State, Step};
use crate::graphics::pen::{mix, Pen, BACK, FULL};
use crate::graphics::{Point, Rect};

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
    codec::to_png(&drawn_icon(size, 0.0))
}

pub fn logo(size: i32) -> Vec<u32> {
    drawn_icon(size, 0.0).pixels
}

#[cfg(any(test, target_os = "macos"))]
pub fn mac_icon() -> Vec<u8> {
    const MARGIN: f64 = 100.0 / 1024.0;
    const SIZES: [(&[u8; 4], i32); 7] = [
        (b"ic11", 32),
        (b"ic12", 64),
        (b"ic07", 128),
        (b"ic13", 256),
        (b"ic08", 256),
        (b"ic14", 512),
        (b"ic10", 1024),
    ];
    let mut icons = vec![];
    for (kind, size) in SIZES {
        let picture = codec::to_png(&drawn_icon(size, MARGIN));
        icons.extend(kind);
        icons.extend((picture.len() as u32 + 8).to_be_bytes());
        icons.extend(picture);
    }
    let mut file = b"icns".to_vec();
    file.extend((icons.len() as u32 + 8).to_be_bytes());
    file.extend(icons);
    file
}

fn drawn_icon(size: i32, margin: f64) -> Pic {
    let mut picture = Pic::new(size, size);
    let canvas = Canvas::on_pixels(&mut picture.pixels, size, size);
    let edge = size as f64 * margin;
    let scale = (size as f64 - 2.0 * edge) / ICON;
    let mut pen = Pen::inside(&canvas, State::default(), scale, Point { x: edge, y: edge });
    let whole = Rect {
        x: 0.0,
        y: 0.0,
        w: ICON,
        h: ICON,
    };
    pen.fill(whole, ROUND, BACK);
    draw_heap(&mut pen, Point { x: 0.0, y: 0.0 }, 1.0);
    drop(pen);
    picture
}

pub fn draw_heap(pen: &mut Pen, corner: Point, size: f64) {
    let place = |point: Point| Point {
        x: corner.x + point.x * size,
        y: corner.y + point.y * size,
    };
    for face in faces() {
        let [first, rest @ ..] = face.corners.map(place);
        let steps = std::iter::once(Step::Move(first)).chain(rest.map(Step::Line));
        pen.shape(&Path(steps.collect()), mix(BACK, FULL, face.light));
    }
}

pub fn draw_name(pen: &mut Pen, corner: Point, size: f64) {
    let thick = THICK * size;
    for [x0, y0, x1, y1] in NAME {
        let ends = [(x0, y0), (x1, y1)].map(|(x, y)| Point {
            x: corner.x + x * size,
            y: corner.y + y * size,
        });
        pen.line(ends[0], ends[1], thick, FULL);
        for end in ends {
            let dot = Rect {
                x: end.x - thick / 2.0,
                y: end.y - thick / 2.0,
                w: thick,
                h: thick,
            };
            pen.fill(dot, thick / 2.0, FULL);
        }
    }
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
            std::fs::write(format!("{folder}/yx.icns"), mac_icon()).unwrap();
        }
    }

    #[test]
    fn the_icon_for_a_mac() {
        let file = mac_icon();
        let number = |at: usize| u32::from_be_bytes(file[at..at + 4].try_into().unwrap()) as usize;
        assert!(file.starts_with(b"icns") && number(4) == file.len());
        let mut at = 8;
        while at < file.len() {
            assert_eq!(&file[at + 8..at + 16], b"\x89PNG\r\n\x1a\n");
            at += number(at + 4);
        }
        assert_eq!(at, file.len());
    }
}
