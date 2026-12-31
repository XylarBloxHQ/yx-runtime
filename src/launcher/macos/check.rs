use std::process::exit;

use super::hardware::read;
use crate::library::{library, symbol};

fn say(good: bool, name: &str, purpose: &str) -> bool {
    println!(
        "{:<8} {name:<24} {purpose}",
        if good { "ok" } else { "MISSING" }
    );
    good
}

pub fn run(_for_every_desktop: bool, tips: impl Fn() -> Vec<String>) -> ! {
    let curl = symbol(library("/usr/lib/libcurl.4.dylib"), "curl_multi_init");
    let network = say(curl != 0, "libcurl", "network");
    let card = read().card.map(|card| card.name);
    let name = card.as_deref().unwrap_or("none");
    let graphics = say(card.is_some(), name, "graphics card for Metal");
    println!();
    if network && graphics {
        println!("Everything is there.");
        for tip in tips() {
            println!("Tip: {tip}");
        }
        exit(0)
    }
    println!("Roblox cannot run on this Mac.");
    exit(1)
}
