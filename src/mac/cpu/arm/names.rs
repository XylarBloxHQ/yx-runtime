use std::arch::naked_asm;
use std::collections::HashMap;
use std::ffi::c_int;

use super::arguments::{printing, reading};
use crate::mac::foundation::constant_uuid;
use crate::mac::objc::Id;
use crate::mac::posix::files;
use crate::mac::system;

mod c {
    use std::ffi::c_int;

    extern "C" {
        pub fn vprintf(format: *const u8, list: usize) -> c_int;
        pub fn vsprintf(to: usize, format: *const u8, list: usize) -> c_int;
        pub fn vsnprintf(to: usize, room: usize, format: *const u8, list: usize) -> c_int;
        pub fn vsscanf(from: *const u8, format: *const u8, list: usize) -> c_int;
        pub fn strtod();
        pub fn pow();
        pub fn round();
        pub fn llround();
        pub fn frexp();
        pub fn ldexp();
        pub fn fma();
    }
}

unsafe extern "C" fn vprintf(format: *const u8, list: usize) -> c_int {
    printing(format, list, |format, list| c::vprintf(format, list))
}

unsafe extern "C" fn vsprintf(to: usize, format: *const u8, list: usize) -> c_int {
    printing(format, list, |format, list| c::vsprintf(to, format, list))
}

unsafe extern "C" fn vsnprintf(to: usize, room: usize, format: *const u8, list: usize) -> c_int {
    printing(format, list, |format, list| {
        c::vsnprintf(to, room, format, list)
    })
}

unsafe extern "C" fn vsscanf(from: *const u8, format: *const u8, list: usize) -> c_int {
    reading(format, list, |format, list| c::vsscanf(from, format, list))
}

macro_rules! with_list {
    ($($name:ident, $named:literal, $function:path;)*) => {
        $(
            #[unsafe(naked)]
            unsafe extern "C" fn $name() {
                naked_asm!(concat!("mov x", $named, ", sp"), "b {f}", f = sym $function)
            }
        )*
    };
}

with_list! {
    printf, 1, vprintf;
    sprintf, 2, vsprintf;
    snprintf, 3, vsnprintf;
    sscanf, 2, vsscanf;
}

macro_rules! with_last {
    ($($name:ident, $load:literal, $function:path;)*) => {
        $(
            #[unsafe(naked)]
            unsafe extern "C" fn $name() {
                naked_asm!($load, "b {f}", f = sym $function)
            }
        )*
    };
}

with_last! {
    open, "ldr x2, [sp]", system::open;
    openat, "ldr x3, [sp]", system::openat;
    fcntl, "ldr x2, [sp]", system::fcntl;
    ioctl, "ldr x2, [sp]", files::ioctl;
    sem_open, "ldp x2, x3, [sp]", files::sem_open;
    shm_open, "ldr x2, [sp]", files::shm_open;
}

#[unsafe(naked)]
unsafe extern "C" fn uuid_with_bytes() {
    naked_asm!(
        "and x1, x1, #0xff",
        "bfi x1, x2, #8, #8",
        "bfi x1, x3, #16, #8",
        "bfi x1, x4, #24, #8",
        "bfi x1, x5, #32, #8",
        "bfi x1, x6, #40, #8",
        "bfi x1, x7, #48, #8",
        "mov x2, sp",
        "b {f}",
        f = sym uuid_from_parts
    )
}

unsafe extern "C" fn uuid_from_parts(_allocator: Id, first: u64, rest: *const [u8; 9]) -> Id {
    let mut bytes = [0; 16];
    bytes[..7].copy_from_slice(&first.to_le_bytes()[..7]);
    bytes[7..].copy_from_slice(&*rest);
    constant_uuid(bytes)
}

#[unsafe(naked)]
unsafe extern "C" fn touch_stack() {
    naked_asm!(
        "stp x9, x10, [sp, #-16]!",
        "mov x10, sp",
        "lsr x9, x9, #12",
        "2: cbz x9, 3f",
        "sub x10, x10, #4096",
        "ldrb wzr, [x10]",
        "sub x9, x9, #1",
        "b 2b",
        "3: ldp x9, x10, [sp], #16",
        "ret"
    )
}

pub fn list(names: &mut HashMap<&'static str, usize>) {
    let without_ending: Vec<_> = names
        .iter()
        .filter_map(|(name, function)| Some((name.strip_suffix("$INODE64")?, *function)))
        .collect();
    names.extend(without_ending);
    for (name, function) in [
        ("__chkstk_darwin", touch_stack as *const () as usize),
        ("printf", printf as *const () as usize),
        ("sprintf", sprintf as *const () as usize),
        ("snprintf", snprintf as *const () as usize),
        ("sscanf", sscanf as *const () as usize),
        ("vprintf", vprintf as *const () as usize),
        ("vsprintf", vsprintf as *const () as usize),
        ("vsnprintf", vsnprintf as *const () as usize),
        ("vsscanf", vsscanf as *const () as usize),
        ("open", open as *const () as usize),
        ("open$NOCANCEL", open as *const () as usize),
        ("openat", openat as *const () as usize),
        ("fcntl", fcntl as *const () as usize),
        ("ioctl", ioctl as *const () as usize),
        ("sem_open", sem_open as *const () as usize),
        ("shm_open", shm_open as *const () as usize),
        ("strtold", c::strtod as *const () as usize),
        ("powl", c::pow as *const () as usize),
        ("roundl", c::round as *const () as usize),
        ("llroundl", c::llround as *const () as usize),
        ("frexpl", c::frexp as *const () as usize),
        ("ldexpl", c::ldexp as *const () as usize),
        ("fmal", c::fma as *const () as usize),
        (
            "CFUUIDGetConstantUUIDWithBytes",
            uuid_with_bytes as *const () as usize,
        ),
    ] {
        names.insert(name, function);
    }
}
