#[cfg(target_os = "linux")]
mod alsa;
mod convert;
pub mod hal;
#[cfg(target_os = "freebsd")]
mod oss;
mod pipewire;
mod stream;

#[cfg(target_os = "linux")]
use alsa as direct;
#[cfg(target_os = "freebsd")]
use oss as direct;

pub fn list(v: &mut std::collections::HashMap<&'static str, usize>) {
    hal::list(v);
    convert::list(v);
}

pub fn register() {}

pub(super) fn microphone_allowed() -> bool {
    std::env::var_os("YX_ALLOW_MICROPHONE").as_deref() != Some(std::ffi::OsStr::new("0"))
}
