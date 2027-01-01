pub mod capture;
pub mod decode;
pub mod microphone;
pub mod pixels;
pub mod samples;

use std::collections::HashMap;

pub fn list(map: &mut HashMap<&'static str, usize>) {
    pixels::list(map);
    pixels::constants(map);
    samples::list(map);
    samples::constants(map);
    decode::list(map);
    decode::constants(map);
    capture::constants(map);
}

pub fn register() {
    pixels::register();
    samples::register();
    decode::register();
    capture::register();
}
