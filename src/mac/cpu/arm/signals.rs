use super::{block, missing};
use crate::util::*;

pub const MASK: usize = 40;
pub const MACHINE: usize = 64;
pub const MACHINE_SIZE: usize = 816;

const BAD_INSTRUCTION: i32 = 4;
const BAD_ADDRESS: i32 = 11;
pub const NEVER_BLOCKED: u64 = 1 << (BAD_INSTRUCTION - 1) | 1 << (BAD_ADDRESS - 1);
pub const NEEDS_OWN_STACK: bool = true;

pub const REGISTERS: usize = 184;
pub const STACK_POINTER: usize = REGISTERS + 31 * 8;
pub const PROGRAM_COUNTER: usize = STACK_POINTER + 8;
const FAULT: usize = 176;
const RECORDS: usize = 464;
const RECORDS_END: usize = RECORDS + 4096;

const MAC_REGISTERS: usize = 16;
const MAC_FLOATS: usize = 288;
const GENERAL: usize = 34 * 8;
const VECTORS: usize = 32 * 16;

const UNIFIED: i32 = 1;
const THREAD: i32 = 6;
const EXCEPTION: i32 = 7;
const FLOAT: i32 = 17;

#[repr(C, align(16))]
pub struct Kept([u8; MACHINE_SIZE]);

impl Kept {
    pub const fn new() -> Kept {
        Kept([0; MACHINE_SIZE])
    }
}

pub unsafe fn repair(signal: i32, info: usize, context: usize) -> bool {
    const FIRST_PAGE: usize = 0x1000;
    const LOOK_BACK: usize = 8;
    const READ_THREAD_REGISTER: u32 = 0xd53b_d060;
    if signal == BAD_INSTRUCTION {
        return missing::compute(context);
    }
    if signal != BAD_ADDRESS || read_at::<usize>(info + 16) >= FIRST_PAGE {
        return false;
    }
    let at: usize = read_at(context + PROGRAM_COUNTER);
    if at < FIRST_PAGE || at & 3 != 0 {
        return false;
    }
    let base = read_at::<u32>(at) >> 5 & 31;
    if base == 31 {
        return false;
    }
    let wanted = READ_THREAD_REGISTER | base;
    if !(1..=LOOK_BACK).any(|back| read_at::<u32>(at - back * 4) == wanted) {
        return false;
    }
    write_at(context + REGISTERS + base as usize * 8, block::current());
    true
}

unsafe fn floats(context: usize) -> Option<usize> {
    const FLOATS_RECORD: u32 = 0x4650_8001;
    let mut at = context + RECORDS;
    while at < context + RECORDS_END {
        let [kind, size]: [u32; 2] = read_at(at);
        if kind == FLOATS_RECORD {
            return Some(at + 8);
        }
        if kind == 0 || size == 0 {
            return None;
        }
        at += size as usize;
    }
    None
}

pub unsafe fn vectors(context: usize) -> Option<usize> {
    Some(floats(context)? + 8)
}

pub unsafe fn to_mac(context: usize, machine: usize) {
    write_at(machine, read_at::<u64>(context + FAULT));
    std::ptr::copy_nonoverlapping(
        (context + REGISTERS) as *const u8,
        (machine + MAC_REGISTERS) as *mut u8,
        GENERAL,
    );
    if let Some(from) = floats(context) {
        let to = machine + MAC_FLOATS;
        std::ptr::copy_nonoverlapping((from + 8) as *const u8, to as *mut u8, VECTORS);
        write_at(to + VECTORS, read_at::<[u32; 2]>(from));
    }
}

pub unsafe fn from_mac(machine: usize, context: usize) {
    std::ptr::copy_nonoverlapping(
        (machine + MAC_REGISTERS) as *const u8,
        (context + REGISTERS) as *mut u8,
        GENERAL,
    );
    if let Some(to) = floats(context) {
        let from = machine + MAC_FLOATS;
        std::ptr::copy_nonoverlapping(from as *const u8, (to + 8) as *mut u8, VECTORS);
        write_at(to, read_at::<[u32; 2]>(from + VECTORS));
    }
}

pub unsafe fn keep(context: usize, kept: *mut Kept) {
    to_mac(context, kept as usize);
}

pub fn is_known(kind: i32) -> bool {
    matches!(kind, UNIFIED | THREAD | EXCEPTION | FLOAT)
}

pub unsafe fn state(kept: *const Kept, kind: i32, to: usize, room: u32) -> Option<u32> {
    let (inner, head) = if kind == UNIFIED {
        (THREAD, 2)
    } else {
        (kind, 0)
    };
    let (from, size) = match inner {
        THREAD => (MAC_REGISTERS, 68),
        EXCEPTION => (0, 4),
        FLOAT => (MAC_FLOATS, 132),
        _ => return None,
    };
    if room < size + head {
        return None;
    }
    if head > 0 {
        write_at(to, [inner as u32, size]);
    }
    std::ptr::copy_nonoverlapping(
        (kept as usize + from) as *const u8,
        (to + head as usize * 4) as *mut u8,
        size as usize * 4,
    );
    Some(size + head)
}
