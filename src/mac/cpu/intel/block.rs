use std::arch::{asm, naked_asm};

use crate::mac::system::tlv_new;

pub unsafe fn set(block: usize) {
    crate::sys::set_gs(block);
}

pub unsafe fn current() -> usize {
    let block: usize;
    asm!("mov {}, gs:[0]", out(reg) block);
    block
}

#[unsafe(naked)]
pub unsafe extern "C" fn variable(d: usize) -> usize {
    naked_asm!(
        "mov rax, [rdi+8]",
        "mov rax, gs:[rax*8+0x2000]",
        "test rax, rax",
        "jz 2f",
        "add rax, [rdi+16]",
        "ret",
        "2:",
        "push rbp",
        "mov rbp, rsp",
        "push rdi",
        "push rsi",
        "push rdx",
        "push rcx",
        "push r8",
        "push r9",
        "push r10",
        "push r11",
        "sub rsp, 256",
        "and rsp, -16",
        "movups [rsp], xmm0",
        "movups [rsp+16], xmm1",
        "movups [rsp+32], xmm2",
        "movups [rsp+48], xmm3",
        "movups [rsp+64], xmm4",
        "movups [rsp+80], xmm5",
        "movups [rsp+96], xmm6",
        "movups [rsp+112], xmm7",
        "movups [rsp+128], xmm8",
        "movups [rsp+144], xmm9",
        "movups [rsp+160], xmm10",
        "movups [rsp+176], xmm11",
        "movups [rsp+192], xmm12",
        "movups [rsp+208], xmm13",
        "movups [rsp+224], xmm14",
        "movups [rsp+240], xmm15",
        "mov rdi, [rdi+8]",
        "call {f}",
        "movups xmm0, [rsp]",
        "movups xmm1, [rsp+16]",
        "movups xmm2, [rsp+32]",
        "movups xmm3, [rsp+48]",
        "movups xmm4, [rsp+64]",
        "movups xmm5, [rsp+80]",
        "movups xmm6, [rsp+96]",
        "movups xmm7, [rsp+112]",
        "movups xmm8, [rsp+128]",
        "movups xmm9, [rsp+144]",
        "movups xmm10, [rsp+160]",
        "movups xmm11, [rsp+176]",
        "movups xmm12, [rsp+192]",
        "movups xmm13, [rsp+208]",
        "movups xmm14, [rsp+224]",
        "movups xmm15, [rsp+240]",
        "lea rsp, [rbp-64]",
        "pop r11",
        "pop r10",
        "pop r9",
        "pop r8",
        "pop rcx",
        "pop rdx",
        "pop rsi",
        "pop rdi",
        "pop rbp",
        "add rax, [rdi+16]",
        "ret",
        f = sym tlv_new
    )
}
