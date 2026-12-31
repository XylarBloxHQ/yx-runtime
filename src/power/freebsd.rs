#[path = "supplies.rs"]
mod supplies;

use crate::sys;

const RUNS_DOWN: u64 = 1;
const IS_CHARGING: u64 = 2;
const IS_NOT_THERE: u64 = 7;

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

fn battery(state: u64, percent: Option<u64>) -> Option<Battery> {
    (state != IS_NOT_THERE).then_some(Battery {
        percent: percent
            .filter(|percent| *percent <= 100)
            .map(|percent| percent as i32),
        is_charging: state & IS_CHARGING != 0,
        runs_down: state & RUNS_DOWN != 0,
    })
}

pub fn batteries() -> Vec<Battery> {
    if let Some(folder) = supplies::chosen() {
        return supplies::batteries_in(&folder);
    }
    let state = sys::number("hw.acpi.battery.state");
    let percent = sys::number("hw.acpi.battery.life");
    let found = state.and_then(|state| battery(state, percent));
    found.into_iter().collect()
}

pub fn has_battery() -> bool {
    !batteries().is_empty()
}

fn judge(batteries: &[Battery], plugged_in: bool) -> Power {
    if batteries.is_empty() {
        Power::Socket
    } else if batteries.iter().any(|battery| battery.runs_down) && !plugged_in {
        Power::BatteryRunsDown
    } else {
        Power::BatteryIsCharging
    }
}

pub fn look() -> Power {
    if let Some(folder) = supplies::chosen() {
        return supplies::look(&folder);
    }
    judge(&batteries(), sys::number("hw.acpi.acline") == Some(1))
}

#[cfg(test)]
#[test]
fn laptops_and_desktops() {
    let look = |state, plugged_in| {
        let batteries: Vec<Battery> = battery(state, Some(50)).into_iter().collect();
        judge(&batteries, plugged_in)
    };
    assert_eq!(look(IS_NOT_THERE, false), Power::Socket);
    assert_eq!(look(RUNS_DOWN, false), Power::BatteryRunsDown);
    assert_eq!(look(RUNS_DOWN | 4, false), Power::BatteryRunsDown);
    assert_eq!(look(RUNS_DOWN, true), Power::BatteryIsCharging);
    assert_eq!(look(IS_CHARGING, true), Power::BatteryIsCharging);
    assert_eq!(battery(0, Some(255)).unwrap().percent, None);
}
