use crate::order::*;
use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize};
use std::sync::{Condvar, Mutex, OnceLock};

use super::objc::{self, *};
use super::vk::{self, Handle};
use crate::util::*;
use crate::{call_block, msg};

#[macro_use]
mod desc;
mod classic;
mod device;
pub mod drivers;
mod encode;
mod finish;
mod format;
mod layer;
mod live;
pub mod measure;
mod memory;
mod own;
mod pace;
mod pipeline;
mod render;
mod resource;
mod shader;
mod stats;
mod sync;
#[allow(non_snake_case)]
mod tape;
mod track;

pub use device::{card, card_name};
pub use layer::shown;
pub use live::{is_slower_than_the_screen, toggle as toggle_counter};
pub use stats::{drawn_size, picture_through_opengl};
pub use sync::{layout, thread};

pub fn list(v: &mut HashMap<&'static str, usize>) {
    device::list(v);
    layer::list(v);
}

pub fn end() {
    stats::end();
}

pub fn register() {
    desc::setup();
    device::register();
    resource::setup();
    shader::register();
    encode::register();
    render::register();
    layer::setup();
    sync::register();
    device::protocols();
}

#[inline(always)]
unsafe fn data_of<T>(o: Id) -> *mut T {
    (o + 16) as *mut T
}

unsafe fn make<T: 'static>(c: &'static str, v: T) -> Id {
    let o = create(class(c));
    debug_assert_eq!(ivars::<T>(o) as *const T as usize, o + 16);
    std::ptr::drop_in_place(data_of::<T>(o));
    std::ptr::write(data_of::<T>(o), v);
    o
}

unsafe fn fill<T: 'static>(c: &'static str, f: impl FnOnce(&mut T)) -> Id {
    let o = create(class(c));
    f(&mut *data_of::<T>(o));
    o
}

#[derive(Default)]
struct Obj(Id);

impl Obj {
    fn keep(o: Id) -> Obj {
        Obj(unsafe { objc_retain(o) })
    }
}

impl Clone for Obj {
    fn clone(&self) -> Obj {
        Obj::keep(self.0)
    }
}

impl Drop for Obj {
    fn drop(&mut self) {
        if self.0 != 0 {
            unsafe { objc_release(self.0) }
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq)]
struct Size {
    w: usize,
    h: usize,
    depth: usize,
}

#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq)]
struct Region {
    x: usize,
    y: usize,
    z: usize,
    size: Size,
}

#[repr(C)]
#[derive(Clone, Copy, Default, Debug, PartialEq)]
struct Range {
    at: usize,
    count: usize,
}

#[macro_export]
macro_rules! metal_once {
    ($($t:tt)*) => {{
        static S: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
        if !S.swap(true, crate::order::Relaxed) {
            eprintln!("yx: Vulkan: {}", format!($($t)*));
        }
    }};
}

use crate::metal_once as once;

unsafe fn error(to: *mut Id, text: &str) {
    eprintln!("yx: Vulkan: {text}");
    if to.is_null() {
        return;
    }
    *to = 0;
    if let Some(object) = class_named("NSError") {
        let info = msg!(
            class("NSDictionary"),
            "dictionaryWithObject:forKey:",
            (Id, Id) -> Id,
            string(text),
            cfstr("NSLocalizedDescription")
        );
        *to = msg!(
            object,
            "errorWithDomain:code:userInfo:",
            (Id, isize, Id) -> Id,
            cfstr("MTLLibraryErrorDomain"),
            3,
            info
        );
    }
}

#[derive(Clone, Copy)]
struct Hash(u64, u64);

impl Hash {
    fn new() -> Hash {
        Hash(0x9e37_79b9_7f4a_7c15, 0xd1b5_4a32_d192_ed03)
    }

    fn word(&mut self, w: u64) {
        let m = (self.0 ^ w) as u128 * 0xa076_1d64_78bd_642f;
        let n = (self.1 ^ w.rotate_left(29)) as u128 * 0xe703_7ed1_a0b4_28db;
        self.0 = (m >> 64) as u64 ^ m as u64 ^ self.1.rotate_left(17);
        self.1 = (n >> 64) as u64 ^ n as u64 ^ w;
    }

    fn bytes(mut self, bytes: &[u8]) -> Hash {
        let chunks = bytes.chunks_exact(8);
        let remainder = chunks.remainder();
        for w in chunks {
            self.word(u64::from_le_bytes(w.try_into().unwrap()));
        }
        let mut list = [0; 8];
        list[..remainder.len()].copy_from_slice(remainder);
        self.word(u64::from_le_bytes(list));
        self.word(bytes.len() as u64);
        self
    }

    fn end(mut self) -> u128 {
        self.word(!0);
        self.word(1);
        (self.0 as u128) << 64 | self.1 as u128
    }
}

fn raw<T>(v: &[T]) -> &[u8] {
    unsafe { std::slice::from_raw_parts(v.as_ptr() as *const u8, std::mem::size_of_val(v)) }
}

const fn sum(mut h: u64, bytes: &[u8]) -> u64 {
    let mut i = 0;
    while i < bytes.len() {
        h = (h ^ bytes[i] as u64).wrapping_mul(0x100_0000_01b3);
        i += 1;
    }
    h
}

const START: u64 = 0xcbf2_9ce4_8422_2325;

struct Gpu {
    inst: usize,
    phys: usize,
    dev: usize,
    queue: usize,
    name: String,
    id: u64,
    driver: u128,
    limits: vk::PhysicalDeviceLimits,
    memory: vk::PhysicalDeviceMemoryProperties,
    vram: u64,
    shares_memory: bool,
    bar: bool,
    pools: [Mutex<memory::Pool>; 6],
    heaps: resource::Heaps,
    zero: u64,
    zero_buffer: Handle,
    zero_off: u64,
    has: Has,
}

const ZEROS: u64 = 1 << 16;

#[derive(Default, Clone, Copy, Debug)]
struct Has {
    binary: bool,
    present_wait: bool,
    null: bool,
    d24s8: bool,
    layouts: bool,
    budget: bool,
}

unsafe impl Sync for Gpu {}

unsafe impl Send for Gpu {}

static mut GPU: *const Gpu = std::ptr::null();

pub struct Graphics {
    pub inst: usize,
    pub phys: usize,
    pub dev: usize,
    pub queue: usize,
}

pub fn graphics() -> Graphics {
    let gpu = gpu();
    Graphics {
        inst: gpu.inst,
        phys: gpu.phys,
        dev: gpu.dev,
        queue: gpu.queue,
    }
}

#[inline(always)]
fn gpu() -> &'static Gpu {
    unsafe { &*GPU }
}
