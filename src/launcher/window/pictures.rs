use std::fs::File;
use std::io::Write;
use std::path::PathBuf;

use super::*;
use crate::launcher::board::Past;
use crate::launcher::hardware::{Card, Hardware, Screen};
use crate::launcher::history::Session;
use crate::launcher::measure::Speed;
use crate::launcher::picked::{Facts, Picked};
use crate::launcher::settings::Settings;
use crate::net::game::Game;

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

fn hardware() -> Hardware {
    Hardware {
        card: Some(Card {
            name: "NVIDIA GeForce RTX 4060".into(),
            shares_memory: false,
            memory: 8 << 30,
            driver: "NVIDIA 580.95, Vulkan 1.4".into(),
        }),
        processor: "Ryzen 5 5600".into(),
        cores: 6,
        threads: 12,
        memory: 16 << 30,
        screens: vec![Screen {
            size: [2560, 1440],
            scale: 1.0,
            rate: 165.0,
        }],
        laptop: false,
    }
}

fn games() -> Vec<Session> {
    let game = |(name, pictures, low): (&str, f64, f64)| Session {
        name: name.into(),
        minutes: 24.0,
        pictures,
        low,
        card: Some(2.9),
        card_was_slow: 0.4,
        level: 9,
        percent: 100,
        size: [2560, 1440],
        ..Session::default()
    };
    [
        ("Castle Siege", 214.0, 131.0),
        ("Night Racers", 262.0, 170.0),
        ("Tower Climb", 331.0, 214.0),
        ("Castle Siege", 226.0, 149.0),
        ("Pizza Shift", 298.0, 188.0),
        ("Night Racers", 281.0, 176.0),
        ("Island Farm", 344.0, 236.0),
        ("Tower Climb", 338.0, 229.0),
        ("Block Harbor", 312.0, 206.0),
    ]
    .map(game)
    .to_vec()
}

fn example() -> Shown {
    let (hardware, games) = (hardware(), games());
    let settings = Settings::default();
    let speed = Some(Speed {
        card: Some(1.21),
        processor: 0.74,
    });
    let facts = Facts {
        hardware: hardware.clone(),
        speed,
        history: games.clone(),
        ..Facts::default()
    };
    Shown {
        view: View::Ready,
        note: say!("Roblox {}", "0.751"),
        news: None,
        past: Past {
            game: Some(Game {
                place: 1,
                name: "Block Harbor".into(),
            }),
            games,
        },
        picked: Some(Picked::new(&settings, &facts)),
        settings,
        hardware: Some(hardware),
        speed,
        measures: false,
        tips: vec![],
        version: Some("0.751".into()),
        installed: true,
        stuck: false,
    }
}

fn paint(window: &mut Window, scale: usize) -> (usize, usize) {
    let size = (WIDTH as usize * scale, HEIGHT as usize * scale);
    let of_the_window = Size {
        wide: size.0 as i32,
        high: size.1 as i32,
        scale: scale as f64,
    };
    window.mood.time = START;
    window.marker = window.tab.index() as f64;
    window.paint(of_the_window, true);
    size
}

fn folder() -> PathBuf {
    PathBuf::from(std::env::var_os("YX_PICTURES").expect("YX_PICTURES is a folder"))
}

#[test]
#[ignore]
fn pictures_for_the_readme() {
    let folder = folder();
    let mut window = Window::new(Board::new(None));
    window.shown = example();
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
    for tab in TABS {
        window.tab = tab;
        let size = paint(&mut window, 2);
        let name = format!("{tab:?}").to_lowercase();
        save(&folder, &name, size, &window.pixels);
    }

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

#[test]
#[ignore]
fn states_of_the_window() {
    let folder = folder();
    let mut window = Window::new(Board::new(None));
    let first_start = Shown {
        past: Past::default(),
        picked: None,
        hardware: None,
        speed: None,
        version: None,
        installed: false,
        ..example()
    };
    let busy = |text: String, part| Shown {
        view: View::Busy(text, part),
        ..example()
    };
    let failed = "Roblox ended before its window came up (signal: 6). See \
                  ~/.local/share/yx/logs/roblox.log";
    let laptop = || {
        Shown {
        tips: vec![
            say!("Only {} GB of memory are free. Close other programs, such as the browser, before you play.", "1.4"),
            say!("The laptop runs on battery, so 60 fps are enough for yx. Plug it in for full speed."),
            say!("The graphics card is the slow part in your games."),
        ],
        ..example()
    }
    };
    let states = [
        ("first", first_start, Tab::Play),
        (
            "loading",
            busy(say!("Downloading {} of {} MB", 73, 170), Some(0.43)),
            Tab::Play,
        ),
        (
            "starting",
            busy(say!("Starting Roblox"), None),
            Tab::Graphics,
        ),
        (
            "failed",
            Shown {
                view: View::Failed(failed.into()),
                ..example()
            },
            Tab::Play,
        ),
        (
            "playing",
            Shown {
                view: View::Playing,
                news: Some(say!("yx {} is out.", "0.1.9")),
                ..example()
            },
            Tab::Play,
        ),
        ("tips", laptop(), Tab::Speed),
        ("laptop", laptop(), Tab::Play),
    ];
    for (name, shown, tab) in states {
        window.shown = shown;
        window.tab = tab;
        let size = paint(&mut window, 1);
        save(&folder, name, size, &window.pixels);
    }
}
