use std::cell::RefCell;
use std::collections::HashMap;

use super::objc::{class, in_a_pool, send, string, Id};
use super::picture::paper;
use crate::graphics::draw::{Canvas, Rgba, State};
use crate::graphics::{Point, Size};

const MARGIN: usize = 2;

fn font(bold: bool, size: f64) -> Id {
    thread_local! {
        static FONTS: RefCell<HashMap<(bool, u64), Id>> = RefCell::default();
    }
    let make = || unsafe {
        let fonts = class("NSFont");
        let font = if bold {
            send!(fonts, "boldSystemFontOfSize:", (f64) -> Id, size)
        } else {
            send!(fonts, "systemFontOfSize:", (f64) -> Id, size)
        };
        send!(font, "retain", () -> Id)
    };
    FONTS.with_borrow_mut(|fonts| *fonts.entry((bold, size.to_bits())).or_insert_with(make))
}

unsafe fn looks(font: Id) -> Id {
    let looks = send!(class("NSMutableDictionary"), "dictionary", () -> Id);
    let white = send!(class("NSColor"), "whiteColor", () -> Id);
    for (name, value) in [("NSFont", font), ("NSColor", white)] {
        send!(looks, "setObject:forKey:", (Id, Id) -> (), value, string(name));
    }
    looks
}

unsafe fn size_of(text: Id, looks: Id) -> Size {
    send!(text, "sizeWithAttributes:", (Id) -> Size, looks)
}

pub fn width(_name: &str, bold: bool, size: f64, text: &str) -> f64 {
    in_a_pool(|| unsafe { size_of(string(text), looks(font(bold, size))).w })
}

pub fn advances(name: &str, bold: bool, size: f64, text: &str) -> Vec<f64> {
    text.char_indices()
        .map(|(at, letter)| width(name, bold, size, &text[..at + letter.len_utf8()]))
        .collect()
}

#[allow(clippy::too_many_arguments)]
pub fn draw(
    state: &State,
    to: &Canvas,
    _name: &str,
    bold: bool,
    size: f64,
    text: &str,
    x: f64,
    y: f64,
    color: Rgba,
) {
    in_a_pool(|| unsafe {
        let font = font(bold, size);
        let (text, looks) = (string(text), looks(font));
        let area = size_of(text, looks);
        let (wide, high) = (
            area.w.ceil() as usize + 2 * MARGIN + 1,
            area.h.ceil() as usize + 2 * MARGIN + 1,
        );
        let mut pixels = vec![0u32; wide * high];
        let below_the_line = -send!(font, "descender", () -> f64);
        let line = below_the_line.ceil();

        let paper = paper(&mut pixels, wide, high);
        let contexts = class("NSGraphicsContext");
        let context = send!(
            contexts,
            "graphicsContextWithCGContext:flipped:",
            (Id, i8) -> Id,
            paper.id(),
            0
        );
        send!(contexts, "saveGraphicsState", () -> ());
        send!(contexts, "setCurrentContext:", (Id) -> (), context);
        let from = Point {
            x: MARGIN as f64 + x - x.floor(),
            y: MARGIN as f64 + line - below_the_line,
        };
        send!(text, "drawAtPoint:withAttributes:", (Point, Id) -> (), from, looks);
        send!(contexts, "restoreGraphicsState", () -> ());
        drop(paper);

        let cover: Vec<u8> = pixels.iter().map(|pixel| (pixel >> 24) as u8).collect();
        let above_the_line = high as i32 - MARGIN as i32 - line as i32;
        let place = (
            x.floor() as i32 - MARGIN as i32,
            y.round() as i32 - above_the_line,
        );
        state.mask(to, &cover, wide as i32, high as i32, wide, place, color);
    });
}
