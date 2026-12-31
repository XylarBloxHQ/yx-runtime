use std::arch::naked_asm;
use std::ffi::c_int;

use super::signals::{MACHINE, MACHINE_SIZE};
use crate::mac::posix::jump::{context_next, trace};
use crate::mac::posix::{signal, text};
use crate::util::*;

const MASK: usize = 168;
const HAS_MASK: usize = 172;

macro_rules! save {
    ($after:literal) => {
        concat!(
            "stp x19, x20, [x0]\n",
            "stp x21, x22, [x0, #16]\n",
            "stp x23, x24, [x0, #32]\n",
            "stp x25, x26, [x0, #48]\n",
            "stp x27, x28, [x0, #64]\n",
            "stp x29, x30, [x0, #80]\n",
            "mov x16, sp\n",
            "str x16, [x0, #96]\n",
            "stp d8, d9, [x0, #104]\n",
            "stp d10, d11, [x0, #120]\n",
            "stp d12, d13, [x0, #136]\n",
            "stp d14, d15, [x0, #152]\n",
            "mrs x16, fpcr\n",
            "str w16, [x0, #176]\n",
            $after
        )
    };
}

#[unsafe(naked)]
pub unsafe extern "C" fn plain_setjmp(b: usize) -> c_int {
    naked_asm!(save!("str wzr, [x0, #172]\nmov w0, #0\nret"))
}

#[unsafe(naked)]
pub unsafe extern "C" fn full_setjmp(b: usize) -> c_int {
    naked_asm!(
        save!(
            "stp x29, x30, [sp, #-16]!\nbl {f}\nldp x29, x30, [sp], #16\nmov w0, #0\nret"
        ),
        f = sym keep_mask
    )
}

#[unsafe(naked)]
pub unsafe extern "C" fn sigsetjmp(b: usize, m: c_int) -> c_int {
    naked_asm!("cbz w1, 2f", "b {full}", "2:", "b {plain}", full = sym full_setjmp, plain = sym plain_setjmp)
}

unsafe extern "C" fn keep_mask(b: usize) {
    write_at(b + MASK, signal::mask(1, None).unwrap_or(0));
    write_at(b + HAS_MASK, 1u32);
}

pub unsafe extern "C" fn longjmp(b: usize, value: c_int) -> ! {
    if read_at::<u32>(b + HAS_MASK) == 1 {
        let _ = signal::mask(3, Some(read_at(b + MASK)));
    }
    jump(b, value)
}

pub unsafe extern "C" fn plain_longjmp(b: usize, v: c_int) -> ! {
    jump(b, v)
}

#[unsafe(naked)]
unsafe extern "C" fn jump(b: usize, value: c_int) -> ! {
    naked_asm!(
        "ldp x19, x20, [x0]",
        "ldp x21, x22, [x0, #16]",
        "ldp x23, x24, [x0, #32]",
        "ldp x25, x26, [x0, #48]",
        "ldp x27, x28, [x0, #64]",
        "ldp x29, x30, [x0, #80]",
        "ldr x16, [x0, #96]",
        "mov sp, x16",
        "ldp d8, d9, [x0, #104]",
        "ldp d10, d11, [x0, #120]",
        "ldp d12, d13, [x0, #136]",
        "ldp d14, d15, [x0, #152]",
        "ldr w16, [x0, #176]",
        "msr fpcr, x16",
        "cmp w1, #0",
        "csinc w0, w1, wzr, ne",
        "ret"
    )
}

const FIRST: usize = MACHINE + 16;
const STACK: usize = FIRST + 31 * 8;
const PROGRAM: usize = STACK + 8;

#[unsafe(naked)]
pub unsafe extern "C" fn getcontext(u: usize) -> c_int {
    naked_asm!(
        "add x16, x0, #{first}",
        "stp xzr, xzr, [x16]",
        "stp x19, x20, [x16, #152]",
        "stp x21, x22, [x16, #168]",
        "stp x23, x24, [x16, #184]",
        "stp x25, x26, [x16, #200]",
        "stp x27, x28, [x16, #216]",
        "stp x29, x30, [x16, #232]",
        "mov x17, sp",
        "stp x17, x30, [x16, #248]",
        "add x16, x16, #272",
        "stp q8, q9, [x16, #128]",
        "stp q10, q11, [x16, #160]",
        "stp q12, q13, [x16, #192]",
        "stp q14, q15, [x16, #224]",
        "mrs x17, fpcr",
        "str wzr, [x16, #512]",
        "str w17, [x16, #516]",
        "stp x29, x30, [sp, #-16]!",
        "bl {head}",
        "ldp x29, x30, [sp], #16",
        "mov w0, #0",
        "ret",
        first = const FIRST,
        head = sym context_head
    )
}

unsafe extern "C" fn context_head(u: usize) {
    write_at(u, 0u32);
    write_at(u + 4, signal::mask(1, None).unwrap_or(0));
    write_at(u + 32, 0usize);
    write_at(u + 40, MACHINE_SIZE);
    write_at(u + 48, u + MACHINE);
}

pub unsafe extern "C" fn setcontext(u: usize) -> c_int {
    let _ = signal::mask(3, Some(read_at(u + 4)));
    let machine: usize = read_at(u + 48);
    restore(if machine == 0 { u + MACHINE } else { machine } + 16)
}

#[unsafe(naked)]
unsafe extern "C" fn restore(registers: usize) -> ! {
    naked_asm!(
        "add x16, x0, #272",
        "ldr w17, [x16, #516]",
        "msr fpcr, x17",
        "ldp q8, q9, [x16, #128]",
        "ldp q10, q11, [x16, #160]",
        "ldp q12, q13, [x16, #192]",
        "ldp q14, q15, [x16, #224]",
        "ldp x17, x16, [x0, #248]",
        "mov sp, x17",
        "ldp x2, x3, [x0, #16]",
        "ldp x4, x5, [x0, #32]",
        "ldp x6, x7, [x0, #48]",
        "ldp x19, x20, [x0, #152]",
        "ldp x21, x22, [x0, #168]",
        "ldp x23, x24, [x0, #184]",
        "ldp x25, x26, [x0, #200]",
        "ldp x27, x28, [x0, #216]",
        "ldp x29, x30, [x0, #232]",
        "ldp x0, x1, [x0]",
        "br x16"
    )
}

#[unsafe(naked)]
unsafe extern "C" fn context_end() {
    naked_asm!("mov x0, x19", "bl {next}", "brk #1", next = sym context_next)
}

#[unsafe(naked)]
pub unsafe extern "C" fn makecontext(u: usize, f: usize, count: c_int) {
    naked_asm!("mov x3, sp", "b {make}", make = sym make)
}

unsafe extern "C" fn make(u: usize, function: usize, count: c_int, arguments: usize) {
    let count = count.max(0) as usize;
    let argument = |place: usize| read_at::<usize>(arguments + place * 8);
    let top = (read_at::<usize>(u + 8) + read_at::<usize>(u + 16)) & !15;
    let on_stack = count.saturating_sub(8);
    let stack = (top - on_stack * 4) & !15;
    for place in 0..on_stack {
        write_at(stack + place * 4, argument(8 + place) as u32);
    }
    for place in 0..count.min(8) {
        write_at(u + FIRST + place * 8, argument(place));
    }
    write_at(u + FIRST + 19 * 8, read_at::<usize>(u + 32));
    write_at(u + FIRST + 29 * 8, 0usize);
    write_at(u + FIRST + 30 * 8, context_end as *const () as usize);
    write_at(u + STACK, stack);
    write_at(u + PROGRAM, function);
}

#[unsafe(naked)]
pub unsafe extern "C" fn swapcontext(o: usize, count: usize) -> c_int {
    naked_asm!(
        "stp x29, x30, [sp, #-32]!",
        "stp x0, x1, [sp, #16]",
        "bl {get}",
        "ldp x0, x1, [sp, #16]",
        "ldp x29, x30, [sp], #32",
        "mov x16, sp",
        "add x17, x0, #{stack}",
        "stp x16, x30, [x17]",
        "str x30, [x17, #-8]",
        "mov x0, x1",
        "b {set}",
        stack = const STACK,
        get = sym getcontext,
        set = sym setcontext
    )
}

#[unsafe(naked)]
pub unsafe extern "C" fn backtrace(b: usize, n: c_int) -> c_int {
    naked_asm!("mov x2, x29", "mov x3, x30", "b {trace}", trace = sym trace)
}

macro_rules! variadic {
    ($($name:ident, $named:literal, $to:path;)*) => {
        $(
            #[unsafe(naked)]
            pub unsafe extern "C" fn $name() {
                naked_asm!(concat!("mov x", $named, ", sp"), "b {f}", f = sym $to)
            }
        )*
    };
}
variadic! {
    asprintf, 2, text::vasprintf;
    sscanf_l, 3, text::vsscanf_l;
    snprintf_l, 4, text::vsnprintf_l;
    fprintf, 2, text::vfprintf;
    fscanf, 2, text::vfscanf;
    sprintf_chk, 4, text::__vsprintf_chk;
    snprintf_chk, 5, text::__vsnprintf_chk;
    syslog, 2, text::vsyslog;
}
