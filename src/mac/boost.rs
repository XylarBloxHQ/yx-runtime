use std::sync::OnceLock;

use super::net::dbus::{text_value, Bus, Val};

const POWER_PATH: &str = "/org/freedesktop/UPower/PowerProfiles";
const POWER_NAMES: [(&str, &str); 2] = [
    ("org.freedesktop.UPower.PowerProfiles", POWER_PATH),
    ("net.hadess.PowerProfiles", "/net/hadess/PowerProfiles"),
];
const GAME_MODE: (&str, &str, &str) = (
    "com.feralinteractive.GameMode",
    "/com/feralinteractive/GameMode",
    "com.feralinteractive.GameMode",
);

fn hold_full_power() -> Option<Bus> {
    let mut bus = Bus::system().ok()?;
    let (name, path) = POWER_NAMES.into_iter().find(|(name, _)| bus.offers(name))?;
    let words = ["performance", "Roblox is running", "yx"].map(text_value);
    match bus.call((name, path, name), "HoldProfile", &words) {
        Ok(_) => {
            eprintln!("yx: the PC runs at full power until Roblox closes");
            Some(bus)
        }
        Err(error) => {
            eprintln!("yx: no full power from the desktop: {}", error.text);
            None
        }
    }
}

fn tell_game_mode() {
    let Ok(mut bus) = Bus::session() else { return };
    if !bus.offers(GAME_MODE.0) {
        return;
    }
    let process = Val::Int(std::process::id() as i32);
    match bus.call(GAME_MODE, "RegisterGame", &[process]) {
        Ok(_) => eprintln!("yx: GameMode knows that Roblox is running"),
        Err(error) => eprintln!("yx: GameMode does not answer: {}", error.text),
    }
}

pub fn wanted() -> bool {
    static WANTED: OnceLock<bool> = OnceLock::new();
    *WANTED.get_or_init(|| std::env::var("YX_BOOST").as_deref() == Ok("1"))
}

pub fn start() {
    if !wanted() {
        return;
    }
    std::thread::spawn(|| {
        std::mem::forget(hold_full_power());
        tell_game_mode();
    });
}
