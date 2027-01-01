use std::sync::atomic::AtomicBool;
use std::sync::OnceLock;
use std::time::Duration;

use super::metal;
use super::net::dbus::{text_value, Bus, Val};
use crate::heat::Watch;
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
const BETWEEN_LOOKS_ON_A_LAPTOP: Duration = Duration::from_secs(5);
const BETWEEN_LOOKS_ON_A_DESKTOP: Duration = Duration::from_secs(15);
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
    *WANTED.get_or_init(|| {
        wants_large_pages(
            std::env::var("YX_LARGE_PAGES").ok().as_deref(),
            says("YX_BOOST", "1"),
        )
    })
}

fn wants_large_pages(setting: Option<&str>, boost: bool) -> bool {
    match setting {
        Some("on") => true,
        Some("off") => false,
        _ => boost,
    }
}

fn full_power_wanted() -> bool {
    says("YX_BOOST", "1") || says("YX_FULL_POWER", "on")
}

pub fn enough_pictures() -> Option<f64> {
    ON_BATTERY.load(Relaxed).then_some(ENOUGH_ON_BATTERY)
}

fn full_power_when_needed() -> bool {
    says("YX_FULL_POWER", "needed")
}

struct Care {
    saves_battery: bool,
    always_full_power: bool,
    full_power_when_needed: bool,
    slow_looks: u32,
    full: Option<FullPower>,
}

impl Care {
    fn look(&mut self, now: Power) {
        let on_battery = now == Power::BatteryRunsDown;
        if self.saves_battery && ON_BATTERY.swap(on_battery, Relaxed) != on_battery {
            eprintln!(
                "yx: {}",
                if on_battery {
                    "the battery runs down, so 60 pictures a second are enough"
                } else {
                    "plugged in again, full speed"
                }
            );
        }
        if on_battery {
            self.slow_looks = 0;
            self.full = None;
        } else if self.wants_full_power() {
            self.full.get_or_insert_with(FullPower::begin);
        }
    }

    fn wants_full_power(&mut self) -> bool {
        const LOOKS_UNTIL_FULL_POWER: u32 = 2;
        if self.always_full_power || self.full.is_some() {
            return true;
        }
        let is_slow = metal::is_slower_than_the_screen();
        self.slow_looks = if is_slow { self.slow_looks + 1 } else { 0 };
        self.full_power_when_needed && self.slow_looks >= LOOKS_UNTIL_FULL_POWER
    }
}

pub fn start() {
    let mut care = Care {
        saves_battery: says("YX_BATTERY", "save"),
        always_full_power: full_power_wanted(),
        full_power_when_needed: full_power_when_needed(),
        slow_looks: 0,
        full: None,
    };
    let from_the_launcher = std::env::var_os("YX_BATTERY").is_some();
    if !from_the_launcher && !care.always_full_power && !care.full_power_when_needed {
        return;
    }
    std::thread::spawn(move || {
        let on_a_laptop = power::has_battery();
        let mut heat = Watch::new(on_a_laptop);
        loop {
            care.look(power::look());
            std::thread::sleep(if on_a_laptop {
                BETWEEN_LOOKS_ON_A_LAPTOP
            } else {
                BETWEEN_LOOKS_ON_A_DESKTOP
            });
            heat.look();
        }
    });
}

#[cfg(test)]
#[test]
fn large_pages_can_be_switched_off_independently_of_full_power() {
    for boost in [false, true] {
        assert_eq!(wants_large_pages(None, boost), boost);
        assert_eq!(wants_large_pages(Some(""), boost), boost);
        assert!(wants_large_pages(Some("on"), boost));
        assert!(!wants_large_pages(Some("off"), boost));
    }
}

#[cfg(test)]
#[test]
fn the_plug_is_pulled_and_put_back() {
    let mut care = Care {
        saves_battery: true,
        always_full_power: false,
        full_power_when_needed: false,
        slow_looks: 0,
        full: None,
    };
    for (now, enough) in [
        (Power::BatteryIsCharging, None),
        (Power::BatteryRunsDown, Some(60.0)),
        (Power::BatteryRunsDown, Some(60.0)),
        (Power::BatteryIsCharging, None),
        (Power::Socket, None),
    ] {
        care.look(now);
        assert_eq!(enough_pictures(), enough, "{now:?}");
        assert!(care.full.is_none());
    }
}
