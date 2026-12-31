use std::io::Read;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use super::facts;
use crate::launcher::hardware::{short_name, Card, Hardware, Screen};
use crate::launcher::measure::milliseconds_of_work;
use crate::mac::appkit::screen;
use crate::mac::posix::info;
use crate::mac::{metal, without_a_program};
use crate::power;

fn values<'a>(text: &'a str, key: &'a str) -> impl Iterator<Item = &'a str> {
    text.lines()
        .filter_map(|line| line.split_once(" = "))
        .filter(move |(name, _)| *name == key)
        .map(|(_, value)| value)
}

fn read_card(text: &str) -> Option<Card> {
    let value = |key| values(text, key).next();
    Some(Card {
        name: value("card").filter(|name| !name.is_empty())?.into(),
        shares_memory: value("shares")? == "yes",
        memory: value("memory")?.parse().ok()?,
        driver: value("driver").unwrap_or("").into(),
    })
}

fn read_screens(text: &str) -> Vec<Screen> {
    let screen = |line: &str| {
        let mut numbers = line.split(' ').map(|word| word.parse::<f64>().ok());
        let mut next = || numbers.next().flatten().filter(|number| *number > 0.0);
        Some(Screen {
            size: [next()? as u32, next()? as u32],
            scale: next()?,
            rate: next()?,
        })
    };
    values(text, "screen").filter_map(screen).collect()
}

pub fn print_card() {
    if let Some(card) = metal::card() {
        let shares = if card.shares_memory { "yes" } else { "no" };
        println!("card = {}\nshares = {shares}", card.name);
        println!("memory = {}\ndriver = {}", card.memory, card.driver);
    }
    for (wide, high, scale, rate) in screen::all() {
        println!("screen = {wide} {high} {scale} {rate}");
    }
}

pub fn print_speed() {
    let work = milliseconds_of_work();
    if metal::card().is_some() {
        without_a_program();
        if let Some(time) = metal::measure::milliseconds_for_a_picture() {
            println!("picture = {time:.4}");
        }
    }
    println!("work = {work:.4}");
}

fn this_program() -> Option<PathBuf> {
    let other = std::env::var_os("YX_PROGRAM").filter(|_| cfg!(test));
    other
        .map(PathBuf::from)
        .or_else(|| std::env::current_exe().ok())
}

fn answer_to(word: &str, seconds: u64) -> Option<String> {
    let mut child = Command::new(this_program()?)
        .arg(word)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .ok()?;
    let begun = Instant::now();
    while child.try_wait().ok()?.is_none() {
        if begun.elapsed().as_secs() >= seconds {
            eprintln!("yx: \"yx {word}\" takes too long");
            child.kill().ok();
            child.wait().ok();
            return None;
        }
        std::thread::sleep(Duration::from_millis(4));
    }
    let mut answer = String::new();
    child.stdout?.read_to_string(&mut answer).ok()?;
    Some(answer)
}

pub fn read() -> Hardware {
    const MOST_SECONDS: u64 = 10;
    let processor = info::cpu();
    let answer = answer_to("card", MOST_SECONDS).unwrap_or_default();
    Hardware {
        card: read_card(&answer),
        processor: short_name(&processor.name),
        cores: processor.physical as usize,
        threads: std::thread::available_parallelism().map_or(1, |count| count.get()),
        memory: facts::memory(),
        screens: read_screens(&answer),
        laptop: power::has_battery(),
    }
}

pub fn measure() -> Option<String> {
    const MOST_SECONDS: u64 = 25;
    answer_to("measure", MOST_SECONDS)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn answers_of_the_system() {
        let answer = "card = A card\nshares = no\nmemory = 5\nscreen = 1920 1080 1.25 143.9\n\
                      screen = 1 2\nscreen = 0 1 1 1\n";
        let card = read_card(answer).unwrap();
        assert_eq!((card.memory, card.shares_memory), (5, false));
        assert_eq!(read_card(""), None);
        let screen = Screen {
            size: [1920, 1080],
            scale: 1.25,
            rate: 143.9,
        };
        assert_eq!(read_screens(answer), [screen]);
    }
}
