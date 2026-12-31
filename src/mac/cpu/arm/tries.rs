use std::arch::global_asm;

use crate::mac::cxx::except::try_personality;

global_asm!(
    ".text",
    ".p2align 4",
    ".globl fb_try",
    ".hidden fb_try",
    ".type fb_try,@function",
    "fb_try:",
    ".cfi_startproc",
    ".cfi_personality 0x1b, {p}",
    "stp x29, x30, [sp, #-16]!",
    ".cfi_def_cfa_offset 16",
    ".cfi_offset x29, -16",
    ".cfi_offset x30, -8",
    "mov x29, sp",
    "mov x9, x0",
    "mov x0, x1",
    "blr x9",
    "mov x0, #0",
    ".globl fb_try_land",
    ".hidden fb_try_land",
    "fb_try_land:",
    "ldp x29, x30, [sp], #16",
    ".cfi_def_cfa_offset 0",
    ".cfi_restore x29",
    ".cfi_restore x30",
    "ret",
    ".cfi_endproc",
    ".size fb_try, .-fb_try",
    p = sym try_personality
);

global_asm!(
    ".globl fb_bottom",
    ".hidden fb_bottom",
    ".type fb_bottom,@function",
    "fb_bottom:",
    ".cfi_startproc",
    ".cfi_undefined x30",
    "mov x9, x0",
    "mov x0, x1",
    "mov x29, #0",
    "blr x9",
    "brk #1",
    ".cfi_endproc",
    ".size fb_bottom, .-fb_bottom"
);
