use std::collections::HashMap;
use std::fs;
use std::hint::black_box;
use std::path::PathBuf;
use std::time::Instant;

use super::hardware::Card;
use crate::files::{data_dir, write_private};

const KIND: &str = "1";
const PICTURE_ON_THE_REFERENCE_CARD: f64 = 0.985;
const ROUNDS_ON_THE_REFERENCE_PROCESSOR: f64 = 4.24;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Speed {
    pub card: Option<f64>,
    pub processor: f64,
}

pub fn milliseconds_of_work() -> f64 {
    const TABLE: usize = 1 << 19;
    const STEPS: usize = 400_000;
    let mut table: Vec<u32> = (0..TABLE as u32)
        .map(|index| index.wrapping_mul(0x9e37_79b1) >> 7)
        .collect();
    let mut round = || {
        let begun = Instant::now();
        let (mut at, mut sum, mut turn) = (1usize, 0.0f64, 0u32);
        for step in 0..STEPS {
            let value = table[at % TABLE];
            if value & 5 == 1 {
                sum += (value as f64).sqrt();
                turn = turn.rotate_left(3) ^ value;
            } else {
                sum = sum * 0.75 + value as f64 * 0.5;
            }
            table[(at ^ step) % TABLE] = value ^ turn;
            at = (at ^ value as usize).wrapping_mul(5).wrapping_add(step);
        }
        black_box(sum);
        begun.elapsed().as_secs_f64() * 1e3
    };
    (0..12).map(|_| round()).fold(f64::MAX, f64::min)
}

fn file() -> PathBuf {
    data_dir().join("measured")
}

fn read(text: &str, card: Option<&Card>) -> Option<Speed> {
    let lines: HashMap<&str, &str> = text
        .lines()
        .filter_map(|line| line.split_once(" = "))
        .collect();
    let same = |key: &str, value: &str| lines.get(key).is_some_and(|text| *text == value);
    let (name, driver) = card.map_or(("", ""), |card| (&card.name, &card.driver));
    if !same("kind", KIND) || !same("card", name) || !same("driver", driver) {
        return None;
    }
    let number = |key: &str| {
        lines
            .get(key)?
            .parse::<f64>()
            .ok()
            .filter(|value| *value > 0.0)
    };
    Some(Speed {
        card: number("picture").map(|time| PICTURE_ON_THE_REFERENCE_CARD / time),
        processor: ROUNDS_ON_THE_REFERENCE_PROCESSOR / number("work")?,
    })
}

pub fn known(card: Option<&Card>) -> Option<Speed> {
    read(&fs::read_to_string(file()).ok()?, card)
}

pub fn understand(card: Option<&Card>, answer: &str, keep: bool) -> Option<Speed> {
    let (name, driver) = card.map_or(("", ""), |card| (&card.name, &card.driver));
    let text = format!("kind = {KIND}\ncard = {name}\ndriver = {driver}\n{answer}");
    let speed = read(&text, card)?;
    if keep {
        if let Err(error) = write_private(&file(), text.as_bytes(), false) {
            eprintln!("yx: {}: {error}", file().display());
        }
    }
    Some(speed)
}
