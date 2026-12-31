use std::fs;
use std::path::{Path, PathBuf};

use super::{Battery, Power};

pub fn chosen() -> Option<PathBuf> {
    std::env::var_os("YX_SUPPLIES").map(PathBuf::from)
}

pub fn batteries_in(folder: &Path) -> Vec<Battery> {
    entries(folder)
        .into_iter()
        .filter(|path| text(path, "type") == "Battery" && text(path, "scope") != "Device")
        .map(|path| {
            let status = text(&path, "status");
            Battery {
                percent: text(&path, "capacity").parse().ok(),
                is_charging: status == "Charging",
                runs_down: status == "Discharging",
            }
        })
        .collect()
}

pub fn look(folder: &Path) -> Power {
    let batteries = batteries_in(folder);
    if batteries.is_empty() {
        return Power::Socket;
    }
    let plugged_in = entries(folder)
        .iter()
        .any(|path| text(path, "type") != "Battery" && text(path, "online") == "1");
    let runs_down = batteries.iter().any(|battery| battery.runs_down);
    if runs_down && !plugged_in {
        Power::BatteryRunsDown
    } else {
        Power::BatteryIsCharging
    }
}

fn entries(folder: &Path) -> Vec<PathBuf> {
    fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .collect()
}

fn text(folder: &Path, file: &str) -> String {
    fs::read_to_string(folder.join(file))
        .unwrap_or_default()
        .trim()
        .to_string()
}
