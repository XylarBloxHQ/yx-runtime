use std::fs::OpenOptions;
use std::io::{BufRead, BufReader};
use std::sync::Mutex;

use super::pane::{post, wake_the_window, KEY_PRESSED, MOVED, PRESSED, RELEASED};
use crate::apple::objc::{class, send, string, Id};
use crate::graphics::Point;

static COMMANDS: Mutex<Vec<String>> = Mutex::new(vec![]);

pub fn listen() {
    let Some(path) = std::env::var_os("YX_TEST_EVENTS") else {
        return;
    };
    let Ok(file) = OpenOptions::new().read(true).write(true).open(path) else {
        return;
    };
    std::thread::spawn(move || {
        for line in BufReader::new(file).lines().map_while(Result::ok) {
            COMMANDS.lock().unwrap().push(line);
            wake_the_window();
        }
    });
}

unsafe fn mouse(kind: usize, at: Point, window: isize) -> Id {
    let pressure = (kind == PRESSED) as u32 as f32;
    send!(
        class("NSEvent"),
        "mouseEventWithType:location:modifierFlags:timestamp:windowNumber:context:eventNumber:\
         clickCount:pressure:",
        (usize, Point, usize, f64, isize, Id, isize, isize, f32) -> Id,
        kind,
        at,
        0,
        0.0,
        window,
        0,
        0,
        1,
        pressure,
    )
}

unsafe fn key(code: u16, window: isize) -> Id {
    send!(
        class("NSEvent"),
        "keyEventWithType:location:modifierFlags:timestamp:windowNumber:context:characters:\
         charactersIgnoringModifiers:isARepeat:keyCode:",
        (usize, Point, usize, f64, isize, Id, Id, Id, i8, u16) -> Id,
        KEY_PRESSED,
        Point::default(),
        0,
        0.0,
        window,
        0,
        string(""),
        string(""),
        0,
        code,
    )
}

pub fn obey(window: isize, height: f64) {
    for line in std::mem::take(&mut *COMMANDS.lock().unwrap()) {
        let words: Vec<&str> = line.split(' ').collect();
        let number = |index: usize| {
            let word: Option<&&str> = words.get(index);
            word.and_then(|word| word.parse::<f64>().ok())
                .unwrap_or(0.0)
        };
        let at = Point {
            x: number(1),
            y: height - number(2),
        };
        let events = unsafe {
            match words[0] {
                "quit" => std::process::exit(0),
                "move" => vec![mouse(MOVED, at, window)],
                "click" => [MOVED, PRESSED, RELEASED]
                    .map(|kind| mouse(kind, at, window))
                    .to_vec(),
                "key" => vec![key(number(1) as u16, window)],
                _ => vec![],
            }
        };
        events.into_iter().for_each(post);
    }
}
