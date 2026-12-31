use std::arch::asm;

use crate::mac::system::uptime;

const SECOND: u64 = 1_000_000_000;

pub fn now() -> u64 {
    let ticks: u64;
    unsafe { asm!("isb", "mrs {}, cntvct_el0", out(reg) ticks, options(nomem, nostack)) }
    ticks
}

fn ticks_per_second() -> u64 {
    let rate: u64;
    unsafe { asm!("mrs {}, cntfrq_el0", out(reg) rate, options(nomem, nostack, pure)) }
    rate.max(1)
}

fn scale(value: u64, from: u64, to: u64) -> u64 {
    (value as u128 * to as u128 / from as u128).min(u64::MAX as u128) as u64
}

pub fn timebase() -> [u32; 2] {
    let rate = ticks_per_second();
    let (mut common, mut rest) = (SECOND, rate);
    while rest != 0 {
        (common, rest) = (rest, common % rest);
    }
    [(SECOND / common) as u32, (rate / common) as u32]
}

pub fn mac_uptime() -> u64 {
    nanoseconds(now())
}

pub fn from_uptime(nanoseconds: u64) -> u64 {
    now().saturating_add_signed(ticks(nanoseconds.wrapping_sub(uptime()) as i64))
}

pub fn to_uptime(ticks: u64) -> u64 {
    let now = now();
    if ticks >= now {
        uptime().saturating_add(nanoseconds(ticks - now))
    } else {
        uptime().saturating_sub(nanoseconds(now - ticks))
    }
}

pub fn ticks(nanoseconds: i64) -> i64 {
    let size = scale(nanoseconds.unsigned_abs(), SECOND, ticks_per_second());
    (size.min(i64::MAX as u64) as i64) * nanoseconds.signum()
}

pub fn nanoseconds(ticks: u64) -> u64 {
    scale(ticks, ticks_per_second(), SECOND)
}

pub fn frequency() -> f64 {
    ticks_per_second() as f64
}
