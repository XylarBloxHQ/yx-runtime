use std::ffi::{c_char, c_void, CStr};

use crate::apple::objc::{class, in_a_pool, selector, send, text_of, Id};
use crate::launcher::hardware::{short_name, Card, Hardware, Screen};
use crate::launcher::measure::milliseconds_of_work;

#[link(name = "Metal", kind = "framework")]
extern "C" {
    fn MTLCreateSystemDefaultDevice() -> Id;
}

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGMainDisplayID() -> u32;
    fn CGDisplayCopyDisplayMode(display: u32) -> usize;
    fn CGDisplayModeGetPixelWidth(mode: usize) -> usize;
    fn CGDisplayModeGetPixelHeight(mode: usize) -> usize;
    fn CGDisplayModeGetWidth(mode: usize) -> usize;
    fn CGDisplayModeRelease(mode: usize);
}

extern "C" {
    fn sysctlbyname(
        name: *const c_char,
        value: *mut c_void,
        size: *mut usize,
        new: *const c_void,
        new_size: usize,
    ) -> i32;
}

fn answer(name: &CStr) -> Option<Vec<u8>> {
    let mut value = vec![0u8; 256];
    let mut size = value.len();
    let result = unsafe {
        sysctlbyname(
            name.as_ptr(),
            value.as_mut_ptr().cast(),
            &mut size,
            std::ptr::null(),
            0,
        )
    };
    value.truncate(size);
    (result == 0).then_some(value)
}

pub fn text(name: &CStr) -> String {
    let mut value = answer(name).unwrap_or_default();
    value.truncate(value.iter().position(|b| *b == 0).unwrap_or(value.len()));
    String::from_utf8_lossy(&value).into_owned()
}

pub fn number(name: &CStr) -> u64 {
    let value = answer(name).unwrap_or_default();
    match value.len() {
        4 => u32::from_ne_bytes(value.try_into().unwrap()) as u64,
        8 => u64::from_ne_bytes(value.try_into().unwrap()),
        _ => 0,
    }
}

fn card() -> Option<Card> {
    in_a_pool(|| unsafe {
        let device = MTLCreateSystemDefaultDevice();
        (device != 0).then(|| Card {
            name: text_of(send!(device, "name", () -> Id)),
            shares_memory: send!(device, "hasUnifiedMemory", () -> i8) != 0,
            memory: send!(device, "recommendedMaxWorkingSetSize", () -> u64),
            driver: "Metal".into(),
        })
    })
}

pub fn print_card() {
    if let Some(card) = card() {
        println!("{}", card.name);
    }
}

pub fn print_speed() {
    println!("work = {:.4}", milliseconds_of_work());
}

pub fn measure() -> Option<String> {
    Some(format!("work = {:.4}\n", milliseconds_of_work()))
}

fn screen() -> Option<Screen> {
    unsafe {
        let mode = CGDisplayCopyDisplayMode(CGMainDisplayID());
        if mode == 0 {
            return None;
        }
        let size = [
            CGDisplayModeGetPixelWidth(mode) as u32,
            CGDisplayModeGetPixelHeight(mode) as u32,
        ];
        let wide = CGDisplayModeGetWidth(mode).max(1);
        CGDisplayModeRelease(mode);
        Some(Screen {
            size,
            scale: size[0] as f64 / wide as f64,
            rate: pictures_a_second() as f64,
        })
    }
}

pub fn read() -> Hardware {
    Hardware {
        card: card(),
        processor: short_name(&text(c"machdep.cpu.brand_string")),
        cores: number(c"hw.physicalcpu") as usize,
        threads: number(c"hw.logicalcpu") as usize,
        memory: number(c"hw.memsize"),
        screens: screen().into_iter().collect(),
        laptop: text(c"hw.model").contains("Book"),
    }
}

pub fn pictures_a_second() -> u32 {
    const USUAL: u32 = 60;
    in_a_pool(|| unsafe {
        let screen = send!(class("NSScreen"), "mainScreen", () -> Id);
        let rate = selector("maximumFramesPerSecond");
        if screen == 0 || send!(screen, "respondsToSelector:", (usize) -> i8, rate) == 0 {
            return USUAL;
        }
        let rate = send!(screen, "maximumFramesPerSecond", () -> isize);
        u32::try_from(rate).unwrap_or(USUAL).max(USUAL)
    })
}
