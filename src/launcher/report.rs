use std::fs;
use std::path::Path;
use std::process::exit;

use super::board::Board;
use super::last;
use super::settings::Settings;
use super::system::report::{computer_name, desktop, system};
use super::system::state::{details, look as look_at_the_system};

const ISSUES: &str = "https://github.com/XylarBloxHQ/yx-runtime/issues";
const MOST_LINES: usize = 40;
const MOST_GAMES: usize = 10;
const LONG_NUMBER: usize = 7;

fn is_hidden_word(word: &str) -> bool {
    let core = word.trim_matches(|letter: char| !letter.is_ascii_alphanumeric());
    let digits = core.split(|letter: char| !letter.is_ascii_digit());
    let digits = digits.map(str::len).max().unwrap_or(0);
    let hex = core.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-');
    let address = core.split('.').count() == 4 && core.split('.').all(|n| n.parse::<u8>().is_ok());
    let link = word.contains("://") || word.contains("roblox-player:");
    link || word.contains('@') || address || digits >= LONG_NUMBER || hex && core.len() >= 16
}

fn without_private_parts(line: &str, home: &str, names: &[String]) -> String {
    let mut line = line.to_string();
    if home.len() > 1 {
        line = line.replace(home, "~");
    }
    for name in names.iter().filter(|name| name.len() > 2) {
        line = line.replace(name.as_str(), "…");
    }
    line.split(' ')
        .map(|word| if is_hidden_word(word) { "…" } else { word })
        .collect::<Vec<_>>()
        .join(" ")
}

fn last_start(log: &Path) -> Vec<String> {
    let text = fs::read(log).unwrap_or_default();
    let home = std::env::var("HOME").unwrap_or_default();
    let names = [std::env::var("USER").unwrap_or_default(), computer_name()];
    let mut lines: Vec<String> = String::from_utf8_lossy(&text)
        .lines()
        .filter(|line| line.starts_with("yx: "))
        .map(|line| without_private_parts(line, &home, &names))
        .collect();
    lines.drain(..lines.len().saturating_sub(MOST_LINES));
    lines
}

pub fn run(board: &'static Board) -> ! {
    let hardware = board.read_hardware();
    let card = hardware.card.as_ref().map_or("none".into(), |card| {
        let megabytes = card.memory >> 20;
        let kind = if card.shares_memory { "shared" } else { "own" };
        format!("{}, {megabytes} MB {kind}, {}", card.name, card.driver)
    });
    println!("yx {} ({})", env!("CARGO_PKG_VERSION"), crate::build_name());
    println!("Roblox {}", board.version().unwrap_or("is not here".into()));
    println!("System: {}", system());
    println!("Desktop: {}", desktop());
    println!("Card: {card}");
    println!(
        "Processor: {}, {} cores, {} threads",
        hardware.processor, hardware.cores, hardware.threads
    );
    println!("Memory: {} MB", hardware.memory >> 20);
    let state = look_at_the_system();
    for detail in details() {
        println!("{detail}");
    }
    board.measure(false);
    board.look_back();
    if let Some(speed) = board.speed() {
        let card = speed
            .card
            .map_or("cannot do Vulkan as yx needs it".into(), |speed| {
                format!("{speed:.2} times the test computer")
            });
        println!("Speed: card {card}, processor {:.2} times", speed.processor);
    }
    if let Some(picked) = board.picked() {
        println!(
            "yx picked: {} ({:?}), {:?}",
            picked.about_the_way(),
            picked.reason,
            picked.choice
        );
        if let Some(level) = picked.by_hand {
            println!("Set by hand in Roblox's menu: graphics {level}");
        }
    }
    for tip in board.tips(&state) {
        println!("Tip: {tip}");
    }

    let settings: Vec<String> = Settings::load()
        .text()
        .lines()
        .filter(|line| !line.starts_with('#'))
        .map(str::to_string)
        .collect();
    println!("Settings: {}", settings.join(", "));
    let variables: Vec<String> = std::env::vars()
        .filter(|(name, _)| name.starts_with("YX_"))
        .map(|(name, value)| format!("{name}={value}"))
        .collect();
    if !variables.is_empty() {
        println!("Variables: {}", variables.join(" "));
    }

    println!("\nThe last games:");
    for game in board.past().games.iter().rev().take(MOST_GAMES) {
        let [wide, high] = game.size;
        let card = game.card.map_or("?".into(), |time| format!("{time:.2}"));
        println!(
            "  {:.0} minutes at {:.0} fps, 1 in 100 below {:.0}; card {card} ms, the slow part \
             {:.0} %; {:.1} processors, {:.0} MB; {wide}x{high} at {} %, graphics {}{}{}{}{}",
            game.minutes,
            game.pictures,
            game.low,
            game.card_was_slow * 100.0,
            game.processors,
            game.megabytes,
            game.percent,
            game.level,
            if game.few_effects {
                ", few effects"
            } else {
                ""
            },
            if game.opengl { ", OpenGL" } else { "" },
            if game.limited { ", limited" } else { "" },
            if game.hot >= 0.05 {
                format!(", hot for {:.0} %", game.hot * 100.0)
            } else {
                String::new()
            }
        );
    }
    println!("\nWhat yx said in the last game:");
    for line in last_start(&last::log_file()) {
        println!("  {line}");
    }
    println!("\nPlease look through this once, then post it at {ISSUES}");
    exit(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn private_parts() {
        let names = ["somebody".to_string(), "pc".into()];
        let clean = |line| without_private_parts(line, "/home/somebody", &names);
        for (line, expected) in [
            ("yx: /home/somebody/x: gone", "yx: ~/x: gone"),
            ("yx: for somebody at 128.116.1.2", "yx: for … at …"),
            ("yx: link roblox://placeId=1 opened", "yx: link … opened"),
            ("yx: game 1234567890 left", "yx: game … left"),
            (
                "yx: server '0a1b2c3d-0a1b-4c4d-8e8f-0a1b2c3d4e5f'",
                "yx: server …",
            ),
            (
                "yx: 5.0 minutes: 984 pictures a second",
                "yx: 5.0 minutes: 984 pictures a second",
            ),
            ("yx: Roblox 0.751.0.99 opens", "yx: Roblox 0.751.0.99 opens"),
            ("yx: 2560x1440 depth", "yx: 2560x1440 depth"),
        ] {
            assert_eq!(clean(line), expected);
        }
    }
}
