use std::sync::atomic::AtomicBool;
use std::sync::OnceLock;
use std::time::Duration;

use super::net::dbus::{text_value, Bus, Val};
use crate::order::Relaxed;
use crate::power::{self, Power};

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
const BETWEEN_LOOKS_AT_THE_BATTERY: Duration = Duration::from_secs(5);
const ENOUGH_ON_BATTERY: f64 = 60.0;

static ON_BATTERY: AtomicBool = AtomicBool::new(false);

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

fn tell_game_mode(word: &str) -> bool {
    let Ok(mut bus) = Bus::session() else {
        return false;
    };
    if !bus.offers(GAME_MODE.0) {
        return false;
    }
    let process = Val::Int(std::process::id() as i32);
    match bus.call(GAME_MODE, word, &[process]) {
        Ok(_) => true,
        Err(error) => {
            eprintln!("yx: GameMode does not answer: {}", error.text);
            false
        }
    }
}

struct FullPower {
    _held: Option<Bus>,
    game_mode: bool,
}

impl FullPower {
    fn begin() -> FullPower {
        let held = hold_full_power();
        let game_mode = tell_game_mode("RegisterGame");
        if game_mode {
            eprintln!("yx: GameMode knows that Roblox is running");
        }
        FullPower {
            _held: held,
            game_mode,
        }
    }
}

impl Drop for FullPower {
    fn drop(&mut self) {
        if self.game_mode {
            tell_game_mode("UnregisterGame");
        }
    }
}

fn says(name: &str, word: &str) -> bool {
    std::env::var(name).as_deref() == Ok(word)
}

pub fn large_pages() -> bool {
    static WANTED: OnceLock<bool> = OnceLock::new();
    *WANTED.get_or_init(|| says("YX_BOOST", "1") || says("YX_LARGE_PAGES", "on"))
}

fn full_power_wanted() -> bool {
    says("YX_BOOST", "1") || says("YX_FULL_POWER", "on")
}

pub fn enough_pictures() -> Option<f64> {
    ON_BATTERY.load(Relaxed).then_some(ENOUGH_ON_BATTERY)
}

pub fn start() {
    let full_power = full_power_wanted();
    let saves = says("YX_BATTERY", "save");
    if !full_power && !saves {
        return;
    }
    std::thread::spawn(move || {
        let mut full = None;
        loop {
            let now = power::look();
            let on_battery = now == Power::BatteryRunsDown;
            if saves && ON_BATTERY.swap(on_battery, Relaxed) != on_battery {
                eprintln!(
                    "yx: {}",
                    if on_battery {
                        "the battery runs down, so 60 pictures a second are enough"
                    } else {
                        "plugged in again, full speed"
                    }
                );
            }
            if full_power && !on_battery {
                full.get_or_insert_with(FullPower::begin);
            } else {
                full = None;
            }
            if now == Power::Socket {
                std::mem::forget(full);
                return;
            }
            std::thread::sleep(BETWEEN_LOOKS_AT_THE_BATTERY);
        }
    });
}
