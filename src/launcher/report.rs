use std::ffi::{c_char, CStr};
use std::fs;
use std::path::Path;
use std::process::exit;

use super::board::Board;
use super::last;
use super::settings::Settings;
use crate::mac::appkit::ui::x11;
use crate::mac::appkit::{screen, wl};

const ISSUES: &str = "https://github.com/usbstarzz-ux/yx/issues";
const MOST_LINES: usize = 40;
const LONG_NUMBER: usize = 7;

extern "C" {
    fn gnu_get_libc_version() -> *const c_char;
}

fn system() -> String {
    let release = fs::read_to_string("/etc/os-release").unwrap_or_default();
    let name = release
        .lines()
        .find_map(|line| line.strip_prefix("PRETTY_NAME="))
        .unwrap_or("Linux")
        .trim_matches(['"', '\'']);
    let kernel = fs::read_to_string("/proc/sys/kernel/osrelease").unwrap_or_default();
    let libc = unsafe { CStr::from_ptr(gnu_get_libc_version()) }.to_string_lossy();
    format!(
        "{name}, Linux {}, glibc {libc}, {}",
        kernel.trim(),
        std::env::consts::ARCH
    )
}

fn desktop() -> String {
    let name = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or("unknown".into());
    let kind = if wl::lib().is_some() {
        "Wayland"
    } else if x11::desk().is_some() {
        "X11"
    } else {
        "no window possible"
    };
    let screens = screen::sizes().join(" and ");
    format!("{name}, {kind}, {screens}")
}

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
    let host = fs::read_to_string("/proc/sys/kernel/hostname").unwrap_or_default();
    let names = [
        std::env::var("USER").unwrap_or_default(),
        host.trim().to_string(),
    ];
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
        "Processor: {}, {} cores",
        hardware.processor, hardware.cores
    );
    println!("Memory: {} MB", hardware.memory >> 20);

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
