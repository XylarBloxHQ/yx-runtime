use std::ffi::{c_int, c_long};

extern "C" {
    fn syscall(n: c_long, ...) -> c_long;
}

pub const MAP_ANON: c_int = 0x20;
pub const MAP_FIXED_NOREPLACE: c_int = 0x100000;
pub const MAP_NORESERVE: c_int = 0x4000;

#[cfg(target_arch = "x86_64")]
const GETTID: c_long = 186;
#[cfg(target_arch = "aarch64")]
const GETTID: c_long = 178;
#[cfg(target_arch = "aarch64")]
pub const FUTEX: c_long = 98;
#[cfg(target_arch = "x86_64")]
pub const FUTEX: c_long = 202;

pub fn gettid() -> u32 {
    unsafe { syscall(GETTID) as u32 }
}

#[cfg(target_arch = "x86_64")]
pub unsafe fn set_gs(pointer: usize) {
    const ARCH_PRCTL: c_long = 158;
    const ARCH_SET_GS: c_long = 0x1001;
    syscall(ARCH_PRCTL, ARCH_SET_GS, pointer);
}

pub unsafe fn futex_wait(address: usize, value: u32, ms: u32) -> bool {
    const FUTEX_WAIT_PRIVATE: c_long = 128;
    const ETIMEDOUT: i32 = 110;
    let time = [(ms / 1000) as i64, (ms % 1000) as i64 * 1_000_000];
    let timeout = if ms == u32::MAX {
        std::ptr::null()
    } else {
        time.as_ptr()
    };
    let result = syscall(FUTEX, address, FUTEX_WAIT_PRIVATE, value as c_long, timeout);
    result >= 0 || std::io::Error::last_os_error().raw_os_error() != Some(ETIMEDOUT)
}

pub unsafe fn futex_wake(address: usize, count: i32) {
    const FUTEX_WAKE_PRIVATE: c_long = 129;
    syscall(FUTEX, address, FUTEX_WAKE_PRIVATE, count as c_long);
}

pub unsafe fn wait_until(address: usize, value: u32, deadline: Option<u64>, shared: bool) -> bool {
    const FUTEX_WAIT_BITSET: c_long = 9;
    const FUTEX_PRIVATE: c_long = 128;
    let time = deadline.map(|ns| [(ns / 1_000_000_000) as i64, (ns % 1_000_000_000) as i64]);
    let result = syscall(
        FUTEX,
        address,
        FUTEX_WAIT_BITSET | if shared { 0 } else { FUTEX_PRIVATE },
        value as c_long,
        time.as_ref()
            .map_or(std::ptr::null(), |time| time as *const _),
        0usize,
        0xffff_ffff as c_long,
    );
    result >= 0 || std::io::Error::last_os_error().raw_os_error() != Some(110)
}

pub unsafe fn wake_waiters(address: usize, count: i32, shared: bool) -> isize {
    syscall(
        FUTEX,
        address,
        if shared { 1 } else { 129 } as c_long,
        count as c_long,
    ) as isize
}
