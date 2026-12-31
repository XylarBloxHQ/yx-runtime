use std::arch::naked_asm;

use crate::mac::trace::{note, ON};

#[unsafe(naked)]
pub unsafe extern "C" fn pass() {
    naked_asm!(
        "adrp x17, {on}",
        "ldrb w17, [x17, #:lo12:{on}]",
        "cbnz w17, 2f",
        "ldr x16, [x16]",
        "br x16",
        "2:",
        "stp x29, x30, [sp, #-16]!",
        "mov x29, sp",
        "stp x1, x0, [sp, #-16]!",
        "stp x3, x2, [sp, #-16]!",
        "stp x5, x4, [sp, #-16]!",
        "stp x7, x6, [sp, #-16]!",
        "stp x16, x8, [sp, #-16]!",
        "stp q0, q1, [sp, #-32]!",
        "stp q2, q3, [sp, #-32]!",
        "stp q4, q5, [sp, #-32]!",
        "stp q6, q7, [sp, #-32]!",
        "mov x0, x16",
        "mov x1, x29",
        "bl {note}",
        "ldp q6, q7, [sp], #32",
        "ldp q4, q5, [sp], #32",
        "ldp q2, q3, [sp], #32",
        "ldp q0, q1, [sp], #32",
        "ldp x16, x8, [sp], #16",
        "ldp x7, x6, [sp], #16",
        "ldp x5, x4, [sp], #16",
        "ldp x3, x2, [sp], #16",
        "ldp x1, x0, [sp], #16",
        "ldp x29, x30, [sp], #16",
        "ldr x16, [x16]",
        "br x16",
        on = sym ON,
        note = sym note
    )
}
