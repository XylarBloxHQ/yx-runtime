use crate::mac::system::uptime;

pub fn timebase() -> [u32; 2] {
    [1, 1]
}

pub fn now() -> u64 {
    uptime()
}

pub fn mac_uptime() -> u64 {
    uptime()
}

pub fn from_uptime(nanoseconds: u64) -> u64 {
    nanoseconds
}

pub fn to_uptime(ticks: u64) -> u64 {
    ticks
}

pub fn ticks(nanoseconds: i64) -> i64 {
    nanoseconds
}

pub fn nanoseconds(ticks: u64) -> u64 {
    ticks
}

pub fn frequency() -> f64 {
    1e9
}
