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
    "push rax",
    ".cfi_def_cfa_offset 16",
    "mov rax, rdi",
    "mov rdi, rsi",
    "call rax",
    "xor eax, eax",
    "pop rcx",
    ".cfi_def_cfa_offset 8",
    "ret",
    ".globl fb_try_land",
    ".hidden fb_try_land",
    "fb_try_land:",
    ".cfi_def_cfa_offset 16",
    "pop rcx",
    ".cfi_def_cfa_offset 8",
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
    ".cfi_undefined rip",
    "push rax",
    ".cfi_def_cfa_offset 16",
    "mov rax, rdi",
    "mov rdi, rsi",
    "call rax",
    "ud2",
    ".cfi_endproc",
    ".size fb_bottom, .-fb_bottom"
);
