mod convert;
pub mod hal;
mod pipewire;
mod stream;

pub fn list(v: &mut std::collections::HashMap<&'static str, usize>) {
    hal::list(v);
    convert::list(v);
}

pub fn register() {}
