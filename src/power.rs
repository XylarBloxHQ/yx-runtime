mod supplies;

use std::path::PathBuf;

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

fn folder() -> PathBuf {
    supplies::chosen().unwrap_or_else(|| SUPPLIES.into())
}

pub fn batteries() -> Vec<Battery> {
    supplies::batteries_in(&folder())
}

pub fn has_battery() -> bool {
    !batteries().is_empty()
}

pub fn look() -> Power {
    supplies::look(&folder())
}

#[cfg(test)]
#[test]
fn laptops_and_desktops() {
    use std::fs;

    let folder = std::env::temp_dir().join(format!("yx-power-{}", std::process::id()));
    let put = |supply: &str, files: &[(&str, &str)]| {
        fs::create_dir_all(folder.join(supply)).unwrap();
        for (file, text) in files {
            fs::write(folder.join(supply).join(file), format!("{text}\n")).unwrap();
        }
    };
    assert_eq!(supplies::look(&folder), Power::Socket);
    put(
        "mouse",
        &[
            ("type", "Battery"),
            ("scope", "Device"),
            ("status", "Discharging"),
        ],
    );
    assert_eq!(supplies::look(&folder), Power::Socket);
    put("AC", &[("type", "Mains"), ("online", "0")]);
    put("BAT0", &[("type", "Battery"), ("status", "Discharging")]);
    assert_eq!(supplies::look(&folder), Power::BatteryRunsDown);
    put("AC", &[("type", "Mains"), ("online", "1")]);
    assert_eq!(supplies::look(&folder), Power::BatteryIsCharging);
    put("AC", &[("type", "Mains"), ("online", "0")]);
    put("BAT0", &[("status", "Not charging")]);
    assert_eq!(supplies::look(&folder), Power::BatteryIsCharging);
    fs::remove_dir_all(folder).unwrap();
}
