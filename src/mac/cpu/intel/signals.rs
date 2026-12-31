use crate::util::*;

pub const MASK: usize = 296;
pub const MACHINE: usize = 56;
pub const NEVER_BLOCKED: u64 = 0;
pub const NEEDS_OWN_STACK: bool = false;

#[inline]
pub unsafe fn repair(_signal: i32, _info: usize, _context: usize) -> bool {
    false
}

pub const MACHINE_SIZE: usize = 712;

const REGISTERS: usize = 40;
const PLACES: [usize; 18] = [8, 9, 10, 11, 12, 13, 14, 15, 4, 5, 6, 1, 3, 0, 2, 7, 16, 17];
const FLOATS: usize = 224;

const THREAD: i32 = 4;
const FLOAT: i32 = 5;
const EXCEPTION: i32 = 6;
const THREAD_WITH_HEAD: i32 = 7;
const FLOAT_WITH_HEAD: i32 = 8;

pub struct Kept {
    registers: [u64; 21],
    floats: [u8; 512],
}

impl Kept {
    pub const fn new() -> Kept {
        Kept {
            registers: [0; 21],
            floats: [0; 512],
        }
    }
}

unsafe fn registers(context: usize, to: usize) {
    for (linux, mac) in PLACES.iter().enumerate() {
        write_at(
            to + mac * 8,
            read_at::<u64>(context + REGISTERS + linux * 8),
        );
    }
    write_at(to + 144, [0x2bu64, 0, 0]);
}

pub unsafe fn keep(context: usize, kept: *mut Kept) {
    registers(context, &raw mut (*kept).registers as usize);
    let floats: usize = read_at(context + FLOATS);
    if floats != 0 {
        std::ptr::copy_nonoverlapping(floats as *const u8, &raw mut (*kept).floats as *mut u8, 512);
    }
}

pub fn is_known(kind: i32) -> bool {
    matches!(kind, 1..=8)
}

pub unsafe fn state(kept: *const Kept, kind: i32, to: usize, room: u32) -> Option<u32> {
    let (inner, head) = match kind {
        THREAD..=EXCEPTION => (kind, 0),
        THREAD_WITH_HEAD => (THREAD, 2),
        FLOAT_WITH_HEAD => (FLOAT, 2),
        _ => return None,
    };
    let size = match inner {
        THREAD => 42,
        FLOAT => 131,
        _ => 4,
    };
    if room < size + head {
        return None;
    }
    let to = if head > 0 {
        write_at(to, [inner as u32, size]);
        to + 8
    } else {
        to
    };
    std::ptr::write_bytes(to as *mut u8, 0, size as usize * 4);
    match inner {
        THREAD => {
            let from = &raw const (*kept).registers as *const u8;
            std::ptr::copy_nonoverlapping(from, to as *mut u8, 168);
        }
        FLOAT => {
            let from = &raw const (*kept).floats as *const u8;
            std::ptr::copy_nonoverlapping(from, (to + 8) as *mut u8, 512);
        }
        _ => {}
    }
    Some(size + head)
}

pub unsafe fn to_mac(context: usize, machine: usize) {
    let register = |place: usize| read_at::<u64>(context + REGISTERS + place * 8);
    write_at(machine, register(20) as u16);
    write_at(machine + 4, register(19) as u32);
    write_at(machine + 8, register(22));
    registers(context, machine + 16);
    let floats: usize = read_at(context + FLOATS);
    if floats != 0 {
        std::ptr::copy_nonoverlapping(floats as *const u8, (machine + 192) as *mut u8, 512);
    }
}

pub unsafe fn to_linux(machine: usize, context: usize) {
    for (linux, mac) in PLACES.iter().enumerate() {
        write_at(
            context + REGISTERS + linux * 8,
            read_at::<u64>(machine + 16 + mac * 8),
        );
    }
    let floats: usize = read_at(context + FLOATS);
    if floats != 0 {
        std::ptr::copy_nonoverlapping((machine + 192) as *const u8, floats as *mut u8, 416);
    }
}
