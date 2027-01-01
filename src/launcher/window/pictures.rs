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
use crate::launcher::tips::tips;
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

const LAUNCHER_SCALE: f64 = 1.5;
const LAUNCHER_PICTURES_A_SECOND: usize = 15;
const SECONDS_OF_PLAY: f64 = 5.6;
const SECONDS_OF_A_TAB: f64 = 3.0;
const SECONDS_OF_SLIDING: f64 = 0.4;

const GAMES: [(&str, f64, f64, f64); 9] = [
    ("Lantern Harbor", 22.0, 171.0, 118.0),
    ("Marble Ministry", 9.0, 208.0, 149.0),
    ("Lantern Harbor", 31.0, 164.0, 121.0),
    ("Tin Can Rally", 14.0, 143.0, 96.0),
    ("Paper Fort Panic", 18.0, 182.0, 131.0),
    ("Marble Ministry", 12.0, 214.0, 155.0),
    ("Tin Can Rally", 25.0, 158.0, 112.0),
    ("Paper Fort Panic", 8.0, 190.0, 140.0),
    ("Lantern Harbor", 40.0, 187.0, 139.0),
];

fn example() -> (Shown, State) {
    let hardware = Hardware {
        card: Some(Card {
            name: "NVIDIA GeForce RTX 5050".into(),
            shares_memory: false,
            memory: 8 << 30,
            driver: "NVIDIA 595.112".into(),
        }),
        processor: "AMD Ryzen 7 7800X3D".into(),
        cores: 8,
        threads: 16,
        memory: 16 << 30,
        screens: vec![Screen {
            size: [1920, 1080],
            scale: 1.0,
            rate: 60.0,
        }],
        laptop: false,
    };
    let speed = Some(Speed {
        card: Some(1.0),
        processor: 1.0,
    });
    let games: Vec<Session> = GAMES
        .into_iter()
        .enumerate()
        .map(|(index, (name, minutes, pictures, low))| Session {
            ended: index as u64 + 1,
            universe: name.len() as u64,
            name: name.into(),
            minutes,
            pictures,
            low,
            card: Some(3.6),
            card_was_slow: 0.3,
            size: [1920, 1080],
            percent: 100,
            level: 8,
            ..Session::default()
        })
        .collect();
    let facts = Facts {
        hardware: hardware.clone(),
        speed,
        history: games.clone(),
        ..Facts::default()
    };
    let settings = Settings::default();
    let picked = Picked::new(&settings, &facts);
    let state = State {
        most_pictures_of_the_screen: Some(144.0),
        ..State::default()
    };
    let game = games.last().map(|last| Game {
        place: 1,
        name: last.name.clone(),
    });
    let shown = Shown {
        view: View::Ready,
        note: say!("Roblox {} is up to date.", "0.751"),
        news: None,
        tips: tips(&settings, &facts, &picked, &state),
        settings,
        past: Past { game, games },
        hardware: Some(hardware),
        speed,
        measures: false,
        picked: Some(picked),
        version: Some("0.751".into()),
        installed: true,
        stuck: false,
    };
    (shown, state)
}

struct Film<'a> {
    window: Window,
    folder: &'a std::path::Path,
    count: usize,
}

impl Film<'_> {
    fn paint(&mut self) -> (usize, usize) {
        let [wide, high] = [WIDTH, HEIGHT].map(|side| (side * LAUNCHER_SCALE) as usize);
        let size = Size {
            wide: wide as i32,
            high: high as i32,
            scale: LAUNCHER_SCALE,
        };
        self.window.paint(size, true);
        (wide, high)
    }

    fn take(&mut self, milliseconds: usize) {
        let size = self.paint();
        let name = format!("launcher-{:03}-{milliseconds}", self.count);
        save(self.folder, &name, size, &self.window.pixels);
        self.count += 1;
    }

    fn go_to(&mut self, tab: Tab, start_of_the_wall: Option<f64>) {
        self.window.tab = tab;
        self.window.entered = 0.0;
        let step = 1.0 / LAUNCHER_PICTURES_A_SECOND as f64;
        let steps = (SECONDS_OF_SLIDING / step).round() as usize;
        for index in 0..steps {
            self.window.slide(step);
            if index + 1 == steps {
                (self.window.marker, self.window.entered) = (tab.index() as f64, 1.0);
            }
            if let Some(start) = start_of_the_wall {
                self.window.mood = mood(start - (steps - index) as f64 * step);
            }
            self.take(1000 / LAUNCHER_PICTURES_A_SECOND);
        }
    }

    fn photograph(&mut self, name: &str) {
        let size = self.paint();
        save(self.folder, name, size, &self.window.pixels);
    }
}

fn film_of_the_launcher(folder: &std::path::Path) {
    let (shown, state) = example();
    let mut window = Window::new(Board::new(None));
    (window.shown, window.state) = (shown, state);
    let mut film = Film {
        window,
        folder,
        count: 0,
    };
    let play = Some(Spot::PLAY);
    let count = (SECONDS_OF_PLAY * LAUNCHER_PICTURES_A_SECOND as f64) as usize;
    for index in 0..count {
        let time = index as f64 / LAUNCHER_PICTURES_A_SECOND as f64;
        film.window.mood = mood(time);
        film.window.hovered = play.filter(|_| (OPEN.0..OPEN.1).contains(&time));
        film.take(1000 / LAUNCHER_PICTURES_A_SECOND);
    }
    film.window.hovered = None;
    for tab in &TABS[1..] {
        film.go_to(*tab, None);
        film.photograph(&format!("tab-{}", format!("{tab:?}").to_lowercase()));
        film.take((SECONDS_OF_A_TAB * 1000.0) as usize);
    }
    film.go_to(Tab::Play, Some(0.0));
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
    film_of_the_launcher(&folder);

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
    let example = || example().0;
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
