use std::arch::{asm, global_asm, naked_asm};

use crate::mac::system::{tlv_new, TLV};

global_asm!(
    ".section .tbss,\"awT\",@nobits",
    ".p2align 3",
    ".globl yx_thread_block",
    ".hidden yx_thread_block",
    ".type yx_thread_block, @tls_object",
    ".size yx_thread_block, 8",
    "yx_thread_block:",
    ".zero 8",
    ".text",
);

pub unsafe fn set(block: usize) {
    asm!(
        "mrs {at}, tpidr_el0",
        "add {at}, {at}, #:tprel_hi12:yx_thread_block, lsl #12",
        "str {block}, [{at}, #:tprel_lo12_nc:yx_thread_block]",
        at = out(reg) _,
        block = in(reg) block,
    );
}

pub unsafe fn current() -> usize {
    let block: usize;
    asm!(
        "mrs {block}, tpidr_el0",
        "add {block}, {block}, #:tprel_hi12:yx_thread_block, lsl #12",
        "ldr {block}, [{block}, #:tprel_lo12_nc:yx_thread_block]",
        block = out(reg) block,
    );
    block
}

#[unsafe(naked)]
pub unsafe extern "C" fn variable(descriptor: usize) -> usize {
    naked_asm!(
        "mrs x16, tpidr_el0",
        "add x16, x16, #:tprel_hi12:yx_thread_block, lsl #12",
        "ldr x16, [x16, #:tprel_lo12_nc:yx_thread_block]",
        "ldr x17, [x0, #8]",
        "add x16, x16, x17, lsl #3",
        "ldr x16, [x16, #{table}]",
        "cbz x16, 2f",
        "ldr x17, [x0, #16]",
        "add x0, x16, x17",
        "ret",
        "2:",
        "stp x29, x30, [sp, #-16]!",
        "mov x29, sp",
        "sub sp, sp, #640",
        "stp x0, x1, [sp]",
        "stp x2, x3, [sp, #16]",
        "stp x4, x5, [sp, #32]",
        "stp x6, x7, [sp, #48]",
        "stp x8, x9, [sp, #64]",
        "stp x10, x11, [sp, #80]",
        "stp x12, x13, [sp, #96]",
        "stp x14, x15, [sp, #112]",
        "stp q0, q1, [sp, #128]",
        "stp q2, q3, [sp, #160]",
        "stp q4, q5, [sp, #192]",
        "stp q6, q7, [sp, #224]",
        "stp q8, q9, [sp, #256]",
        "stp q10, q11, [sp, #288]",
        "stp q12, q13, [sp, #320]",
        "stp q14, q15, [sp, #352]",
        "stp q16, q17, [sp, #384]",
        "stp q18, q19, [sp, #416]",
        "stp q20, q21, [sp, #448]",
        "stp q22, q23, [sp, #480]",
        "stp q24, q25, [sp, #512]",
        "stp q26, q27, [sp, #544]",
        "stp q28, q29, [sp, #576]",
        "stp q30, q31, [sp, #608]",
        "ldr x0, [x0, #8]",
        "bl {new}",
        "mov x16, x0",
        "ldp q0, q1, [sp, #128]",
        "ldp q2, q3, [sp, #160]",
        "ldp q4, q5, [sp, #192]",
        "ldp q6, q7, [sp, #224]",
        "ldp q8, q9, [sp, #256]",
        "ldp q10, q11, [sp, #288]",
        "ldp q12, q13, [sp, #320]",
        "ldp q14, q15, [sp, #352]",
        "ldp q16, q17, [sp, #384]",
        "ldp q18, q19, [sp, #416]",
        "ldp q20, q21, [sp, #448]",
        "ldp q22, q23, [sp, #480]",
        "ldp q24, q25, [sp, #512]",
        "ldp q26, q27, [sp, #544]",
        "ldp q28, q29, [sp, #576]",
        "ldp q30, q31, [sp, #608]",
        "ldp x2, x3, [sp, #16]",
        "ldp x4, x5, [sp, #32]",
        "ldp x6, x7, [sp, #48]",
        "ldp x8, x9, [sp, #64]",
        "ldp x10, x11, [sp, #80]",
        "ldp x12, x13, [sp, #96]",
        "ldp x14, x15, [sp, #112]",
        "ldp x0, x1, [sp]",
        "mov sp, x29",
        "ldp x29, x30, [sp], #16",
        "ldr x17, [x0, #16]",
        "add x0, x16, x17",
        "ret",
        table = const TLV,
        new = sym tlv_new,
    )
}
