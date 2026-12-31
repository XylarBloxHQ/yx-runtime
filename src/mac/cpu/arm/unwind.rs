use std::arch::{asm, naked_asm};

use super::signals;
use crate::sys;
use crate::util::*;

pub const COUNT: usize = 41;
pub type Regs = [usize; COUNT];

const FRAME: usize = 29;
const LINK: usize = 30;
pub const SP: usize = 31;
pub const IP: usize = 32;
const FLOATS: usize = 33;

pub const FIRST_CFA: usize = SP;
pub const DWARF_MODE: usize = 3;
pub const RETURNS_IN_A_REGISTER: bool = true;

pub fn place(number: usize) -> usize {
    match number {
        0..=SP => number,
        72..=79 => number - 72 + FLOATS,
        _ => COUNT,
    }
}

pub fn without_signature(address: usize) -> usize {
    let mut plain = address;
    unsafe {
        asm!(
            "mov {kept}, x30",
            "mov x30, {address}",
            "hint #7",
            "mov {address}, x30",
            "mov x30, {kept}",
            kept = out(reg) _,
            address = inout(reg) plain,
        );
    }
    plain
}

pub unsafe fn before_signal(regs: &Regs) -> Option<Regs> {
    const RETURN_FROM_SIGNAL: [u32; 2] = [0xd280_1168, 0xd400_0001];
    const INFO_SIZE: usize = 128;
    let mut found = [0u32; 2];
    let readable = regs[IP] >= 4096
        && regs[IP] & 3 == 0
        && sys::read_carefully(regs[IP], 8, found.as_mut_ptr() as usize);
    if !readable || found != RETURN_FROM_SIGNAL {
        return None;
    }
    let context = regs[SP] + INFO_SIZE;
    let mut before = *regs;
    let general: [usize; IP + 1] = read_at(context + signals::REGISTERS);
    before[..=IP].copy_from_slice(&general);
    if let Some(vectors) = signals::vectors(context) {
        for number in 0..8 {
            before[FLOATS + number] = read_at(vectors + (8 + number) * 16);
        }
    }
    Some(before)
}

pub unsafe fn step(encoding: u32, _start: usize, old: &Regs, regs: &mut Regs) {
    const WITH_FRAME: u32 = 4;
    const PAIRS: [(u32, usize); 9] = [
        (0x1, 19),
        (0x2, 21),
        (0x4, 23),
        (0x8, 25),
        (0x10, 27),
        (0x100, FLOATS),
        (0x200, FLOATS + 2),
        (0x400, FLOATS + 4),
        (0x800, FLOATS + 6),
    ];
    let with_frame = encoding >> 24 & 15 == WITH_FRAME;
    let stack_size = (encoding >> 12 & 0xfff) as usize * 16;
    let mut saved = if with_frame {
        old[FRAME]
    } else {
        old[SP] + stack_size
    };
    for (bit, first) in PAIRS {
        if encoding & bit != 0 {
            regs[first] = read_at(saved - 8);
            regs[first + 1] = read_at(saved - 16);
            saved -= 16;
        }
    }
    if with_frame {
        regs[SP] = old[FRAME] + 16;
        regs[LINK] = read_at(old[FRAME] + 8);
        regs[FRAME] = read_at(old[FRAME]);
    } else {
        regs[SP] = old[SP] + stack_size;
    }
    regs[IP] = regs[LINK];
}

#[unsafe(naked)]
pub unsafe extern "C" fn install(regs: *const Regs) -> ! {
    naked_asm!(
        "ldp d8, d9, [x0, #264]",
        "ldp d10, d11, [x0, #280]",
        "ldp d12, d13, [x0, #296]",
        "ldp d14, d15, [x0, #312]",
        "ldp x2, x3, [x0, #16]",
        "ldp x4, x5, [x0, #32]",
        "ldp x6, x7, [x0, #48]",
        "ldp x8, x9, [x0, #64]",
        "ldp x10, x11, [x0, #80]",
        "ldp x12, x13, [x0, #96]",
        "ldp x14, x15, [x0, #112]",
        "ldp x20, x21, [x0, #160]",
        "ldp x22, x23, [x0, #176]",
        "ldp x24, x25, [x0, #192]",
        "ldp x26, x27, [x0, #208]",
        "ldp x28, x29, [x0, #224]",
        "ldr x19, [x0, #152]",
        "ldr x30, [x0, #240]",
        "ldp x16, x17, [x0, #248]",
        "mov sp, x16",
        "ldp x0, x1, [x0]",
        "br x17"
    )
}

macro_rules! entry {
    ($name:ident, $function:path) => {
        std::arch::global_asm!(
            ".text",
            ".p2align 2",
            concat!(".globl ", stringify!($name)),
            concat!(".hidden ", stringify!($name)),
            concat!(".type ", stringify!($name), ",@function"),
            concat!(stringify!($name), ":"),
            "sub sp, sp, #336",
            "stp x0, x1, [sp, #0]",
            "stp x2, x3, [sp, #16]",
            "stp x4, x5, [sp, #32]",
            "stp x6, x7, [sp, #48]",
            "stp x8, x9, [sp, #64]",
            "stp x10, x11, [sp, #80]",
            "stp x12, x13, [sp, #96]",
            "stp x14, x15, [sp, #112]",
            "stp x16, x17, [sp, #128]",
            "stp x18, x19, [sp, #144]",
            "stp x20, x21, [sp, #160]",
            "stp x22, x23, [sp, #176]",
            "stp x24, x25, [sp, #192]",
            "stp x26, x27, [sp, #208]",
            "stp x28, x29, [sp, #224]",
            "add x16, sp, #336",
            "stp x30, x16, [sp, #240]",
            "str x30, [sp, #256]",
            "stp d8, d9, [sp, #264]",
            "stp d10, d11, [sp, #280]",
            "stp d12, d13, [sp, #296]",
            "stp d14, d15, [sp, #312]",
            "mov x3, sp",
            "bl {function}",
            "ldr x30, [sp, #240]",
            "add sp, sp, #336",
            "ret",
            concat!(".size ", stringify!($name), ", .-", stringify!($name)),
            function = sym $function
        );
    };
}

macro_rules! same {
    ($name:ident, $function:path) => {
        std::arch::global_asm!(
            ".text",
            ".p2align 2",
            concat!(".globl ", stringify!($name)),
            concat!(".hidden ", stringify!($name)),
            concat!(".type ", stringify!($name), ",@function"),
            concat!(stringify!($name), ":"),
            "b {function}",
            concat!(".size ", stringify!($name), ", .-", stringify!($name)),
            function = sym $function
        );
    };
}

pub(crate) use {entry, same};
