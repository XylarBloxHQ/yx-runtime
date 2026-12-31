mod convert;
mod hal;
mod pipewire;
mod stream;

pub fn list(v: &mut std::collections::HashMap<&'static str, usize>) {
    hal::list(v);
    convert::list(v);
}

pub fn register() {}

fn microphone_allowed() -> bool {
    std::env::var_os("YX_ALLOW_MICROPHONE").as_deref() != Some(std::ffi::OsStr::new("0"))
}
