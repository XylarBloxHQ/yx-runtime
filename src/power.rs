use std::fs;
use std::path::{Path, PathBuf};

const SUPPLIES: &str = "/sys/class/power_supply";

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Power {
    Socket,
    BatteryIsCharging,
    BatteryRunsDown,
}

pub struct Battery {
    pub percent: Option<i32>,
    pub is_charging: bool,
    pub runs_down: bool,
}

fn text(folder: &Path, file: &str) -> String {
    let text = fs::read_to_string(folder.join(file)).unwrap_or_default();
    text.trim().to_string()
}

fn supplies(folder: &Path) -> Vec<PathBuf> {
    let entries = fs::read_dir(folder).into_iter().flatten().flatten();
    entries.map(|entry| entry.path()).collect()
}

fn folder() -> PathBuf {
    std::env::var_os("YX_SUPPLIES").map_or(SUPPLIES.into(), PathBuf::from)
}

pub fn batteries() -> Vec<Battery> {
    let battery = |path: PathBuf| {
        let status = text(&path, "status");
        Battery {
            percent: text(&path, "capacity").parse().ok(),
            is_charging: status == "Charging",
            runs_down: status == "Discharging",
        }
    };
    batteries_in(&folder()).into_iter().map(battery).collect()
}

pub fn has_battery() -> bool {
    !batteries().is_empty()
}

fn batteries_in(folder: &Path) -> Vec<PathBuf> {
    supplies(folder)
        .into_iter()
        .filter(|path| text(path, "type") == "Battery" && text(path, "scope") != "Device")
        .collect()
}

fn look_in(folder: &Path) -> Power {
    let batteries = batteries_in(folder);
    if batteries.is_empty() {
        return Power::Socket;
    }
    let plugged_in = supplies(folder)
        .iter()
        .any(|path| text(path, "type") != "Battery" && text(path, "online") == "1");
    let runs_down = batteries
        .iter()
        .any(|path| text(path, "status") == "Discharging");
    if runs_down && !plugged_in {
        Power::BatteryRunsDown
    } else {
        Power::BatteryIsCharging
    }
}

pub fn look() -> Power {
    look_in(&folder())
}

#[cfg(test)]
#[test]
fn laptops_and_desktops() {
    let folder = std::env::temp_dir().join(format!("yx-power-{}", std::process::id()));
    let put = |supply: &str, files: &[(&str, &str)]| {
        fs::create_dir_all(folder.join(supply)).unwrap();
        for (file, text) in files {
            fs::write(folder.join(supply).join(file), format!("{text}\n")).unwrap();
        }
    };
    assert_eq!(look_in(&folder), Power::Socket);
    put(
        "mouse",
        &[
            ("type", "Battery"),
            ("scope", "Device"),
            ("status", "Discharging"),
        ],
    );
    assert_eq!(look_in(&folder), Power::Socket);
    put("AC", &[("type", "Mains"), ("online", "0")]);
    put("BAT0", &[("type", "Battery"), ("status", "Discharging")]);
    assert_eq!(look_in(&folder), Power::BatteryRunsDown);
    put("AC", &[("type", "Mains"), ("online", "1")]);
    assert_eq!(look_in(&folder), Power::BatteryIsCharging);
    put("AC", &[("type", "Mains"), ("online", "0")]);
    put("BAT0", &[("status", "Not charging")]);
    assert_eq!(look_in(&folder), Power::BatteryIsCharging);
    fs::remove_dir_all(folder).unwrap();
}
