use std::fs::File;
use std::io::Write;
use std::path::PathBuf;

use super::*;

const PICTURES_A_SECOND: usize = 20;
const SECONDS: f64 = 7.0;
const SECONDS_OF_BLENDING: f64 = 1.0;
const START: f64 = 43.0;
const OPEN: (f64, f64) = (0.7, 4.1);
const SPIN: (f64, f64) = (0.8, 5.2);

fn openness(time: f64) -> f64 {
    let (mut open, mut push) = (0.0, 0.0);
    let step = 0.002;
    for i in 0..(time / step).max(0.0) as usize {
        let now = i as f64 * step;
        let goal = if (OPEN.0..OPEN.1).contains(&now) {
            0.5
        } else {
            0.0
        };
        push += ((goal - open) * 190.0 - push * 16.0) * step;
        open += push * step;
    }
    open
}

fn mood(time: f64) -> Mood {
    let along = ((time - SPIN.0) / (SPIN.1 - SPIN.0)).clamp(0.0, 1.0);
    let turned = along * along * along * (along * (along * 6.0 - 15.0) + 10.0);
    let time_of_day = START + time;
    let sway = (time_of_day * 0.35).sin() * 0.12;
    Mood {
        time: time_of_day,
        open: openness(time),
        spin: turned * TAU - sway,
        ..Mood::default()
    }
}

fn blended(new: &[u32], old: &[u32], share: f64) -> Vec<u32> {
    let part = |a: u32, b: u32, shift: u32| {
        let (a, b) = ((a >> shift & 255) as f64, (b >> shift & 255) as f64);
        ((a + (b - a) * share).round() as u32) << shift
    };
    new.iter()
        .zip(old)
        .map(|(a, b)| 0xff00_0000 | part(*a, *b, 0) | part(*a, *b, 8) | part(*a, *b, 16))
        .collect()
}

fn loop_of(mut picture: impl FnMut(&Mood) -> Vec<u32>, mut save: impl FnMut(usize, &[u32])) {
    for i in 0..(SECONDS * PICTURES_A_SECOND as f64) as usize {
        let time = i as f64 / PICTURES_A_SECOND as f64;
        let share = (time - SECONDS + SECONDS_OF_BLENDING) / SECONDS_OF_BLENDING;
        let mut pixels = picture(&mood(time));
        if share > 0.0 {
            pixels = blended(&pixels, &picture(&mood(time - SECONDS)), share);
        }
        save(i, &pixels);
    }
}

fn save(folder: &std::path::Path, name: &str, size: (usize, usize), pixels: &[u32]) {
    let mut file = File::create(folder.join(format!("{name}.ppm"))).unwrap();
    write!(file, "P6\n{} {}\n255\n", size.0, size.1).unwrap();
    let bytes: Vec<u8> = pixels
        .iter()
        .flat_map(|pixel| [16, 8, 0].map(|shift| (pixel >> shift) as u8))
        .collect();
    file.write_all(&bytes).unwrap();
}

#[test]
#[ignore]
fn pictures_for_the_readme() {
    let folder = PathBuf::from(std::env::var_os("YX_PICTURES").expect("YX_PICTURES is a folder"));
    let board = Board::new(None);
    board.read_hardware();
    let mut window = Window::new(board);
    let (wide, high) = (WIDTH as usize * 2, HEIGHT as usize * 2);
    loop_of(
        |mood| {
            window.mood = *mood;
            let size = Size {
                wide: wide as i32,
                high: high as i32,
                scale: 2.0,
            };
            window.paint(size, false);
            window.pixels.clone()
        },
        |i, pixels| save(&folder, &format!("launcher-{i:03}"), (wide, high), pixels),
    );

    let (columns, rows) = (110, 65);
    let mut wall = Wall::new(columns, rows);
    loop_of(
        |mood| {
            wall.draw(mood, (34.0, 35.0), 10.5);
            wall.name(60.0, 20.0, 11.5, f64::MAX);
            let grey = |lamp: &f32| (lamp.min(1.0) * 255.0).round() as u32 * 0x01_0101;
            wall.lamps.iter().map(grey).collect()
        },
        |i, pixels| save(&folder, &format!("wall-{i:03}"), (columns, rows), pixels),
    );
}
