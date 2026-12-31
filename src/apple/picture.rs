use std::ffi::c_void;

use super::objc::Id;

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFDataCreate(maker: Id, bytes: *const c_void, count: isize) -> Id;
    fn CFRelease(thing: Id);
}

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGColorSpaceCreateDeviceRGB() -> Id;
    fn CGDataProviderCreateWithCFData(data: Id) -> Id;
    fn CGImageCreate(
        wide: usize,
        high: usize,
        bits_of_a_part: usize,
        bits_of_a_pixel: usize,
        bytes_of_a_row: usize,
        colors: Id,
        layout: u32,
        source: Id,
        decode: usize,
        smooth: bool,
        intent: i32,
    ) -> Id;
    fn CGBitmapContextCreate(
        memory: *mut c_void,
        wide: usize,
        high: usize,
        bits_of_a_part: usize,
        bytes_of_a_row: usize,
        colors: Id,
        layout: u32,
    ) -> Id;
}

const BLUE_FIRST: u32 = 2 << 12;
const ALPHA_IN_FRONT: u32 = 2;
const NOTHING_IN_FRONT: u32 = 6;

pub struct Owned(Id);

impl Owned {
    pub fn id(&self) -> Id {
        self.0
    }
}

impl Drop for Owned {
    fn drop(&mut self) {
        if self.0 != 0 {
            unsafe { CFRelease(self.0) }
        }
    }
}

pub fn picture(pixels: &[u32], wide: usize, high: usize) -> Owned {
    unsafe {
        let bytes = size_of_val(pixels) as isize;
        let data = Owned(CFDataCreate(0, pixels.as_ptr() as *const c_void, bytes));
        let source = Owned(CGDataProviderCreateWithCFData(data.id()));
        let colors = Owned(CGColorSpaceCreateDeviceRGB());
        Owned(CGImageCreate(
            wide,
            high,
            8,
            32,
            wide * 4,
            colors.id(),
            BLUE_FIRST | NOTHING_IN_FRONT,
            source.id(),
            0,
            false,
            0,
        ))
    }
}

pub fn paper(pixels: &mut [u32], wide: usize, high: usize) -> Owned {
    assert!(pixels.len() >= wide * high);
    unsafe {
        let colors = Owned(CGColorSpaceCreateDeviceRGB());
        Owned(CGBitmapContextCreate(
            pixels.as_mut_ptr() as *mut c_void,
            wide,
            high,
            8,
            wide * 4,
            colors.id(),
            BLUE_FIRST | ALPHA_IN_FRONT,
        ))
    }
}
