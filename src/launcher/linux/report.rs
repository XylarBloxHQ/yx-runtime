use std::ffi::{c_char, CStr};
use std::fs;

use crate::mac::appkit::ui::x11;
use crate::mac::appkit::{screen, wl};
use crate::sys;

extern "C" {
    fn gnu_get_libc_version() -> *const c_char;
}

pub fn system() -> String {
    let release = fs::read_to_string("/etc/os-release").unwrap_or_default();
    let name = release
        .lines()
        .find_map(|line| line.strip_prefix("PRETTY_NAME="))
        .unwrap_or("Linux")
        .trim_matches(['"', '\'']);
    let kernel = fs::read_to_string("/proc/sys/kernel/osrelease").unwrap_or_default();
    let libc = unsafe { CStr::from_ptr(gnu_get_libc_version()) }.to_string_lossy();
    let below = match sys::freebsd_below() {
        Some(version) => format!("{version} with Linux programs from "),
        None => String::new(),
    };
    format!(
        "{below}{name}, Linux {}, glibc {libc}, {}",
        kernel.trim(),
        std::env::consts::ARCH
    )
}

pub fn desktop() -> String {
    let name = std::env::var("XDG_CURRENT_DESKTOP").unwrap_or("unknown".into());
    let kind = if wl::lib().is_some() {
        "Wayland"
    } else if x11::desk().is_some() {
        "X11"
    } else {
        "no window possible"
    };
    let screens = screen::sizes().join(" and ");
    format!("{name}, {kind}, {screens}")
}

pub fn computer_name() -> String {
    let name = fs::read_to_string("/proc/sys/kernel/hostname").unwrap_or_default();
    name.trim().to_string()
}
