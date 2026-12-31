use std::collections::HashMap;

pub mod cg;
pub mod io;

pub use crate::graphics::{codec, draw, font, pen, Matrix, Point, Rect, Size};

pub fn list(map: &mut HashMap<&'static str, usize>) {
    cg::list(map);
    cg::constants(map);
    io::list(map);
}

pub fn register() {
    cg::register();
    io::setup();
}
