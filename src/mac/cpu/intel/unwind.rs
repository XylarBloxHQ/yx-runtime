use crate::util::*;

pub const COUNT: usize = 17;
pub type Regs = [usize; COUNT];

const BP: usize = 6;
pub const SP: usize = 7;
pub const IP: usize = 16;

pub const FIRST_CFA: usize = SP;
pub const DWARF_MODE: usize = 4;
pub const RETURNS_IN_A_REGISTER: bool = false;

pub fn place(number: usize) -> usize {
    number.min(COUNT)
}

pub fn without_signature(address: usize) -> usize {
    address
}

pub unsafe fn before_signal(_regs: &Regs) -> Option<Regs> {
    None
}

pub unsafe fn step(e: u32, start: usize, old: &Regs, regs: &mut Regs) {
    const NUMBER: [usize; 7] = [0, 3, 12, 13, 14, 15, BP];
    if e >> 24 & 15 == 1 {
        let bp = old[BP];
        let at = bp - (e >> 16 & 0xff) as usize * 8;
        for i in 0..5 {
            let index = (e >> (i * 3) & 7) as usize;
            if (1..6).contains(&index) {
                regs[NUMBER[index]] = read_at(at + i * 8);
            }
        }
        regs[SP] = bp + 16;
        regs[IP] = read_at(bp + 8);
        regs[BP] = read_at(bp);
        return;
    }
    let imm = (e >> 16 & 0xff) as usize;
    let count = (e >> 10 & 7) as usize;
    let size = if e >> 24 & 15 == 2 {
        imm * 8
    } else {
        read_at::<u32>(start + imm) as usize + (e >> 13 & 7) as usize * 8
    };
    let top = old[SP] + size;
    let mut perm = (e & 0x3ff) as usize;

    let f: &[usize] = match count {
        5 | 6 => &[120, 24, 6, 2, 1],
        4 => &[60, 12, 3, 1],
        3 => &[20, 4, 1],
        2 => &[5, 1],
        1 => &[1],
        _ => &[],
    };
    let mut free = 0b111_1110u32;
    for i in 0..count.min(6) {
        let d = f.get(i).map_or(0, |f| {
            let d = perm / f;
            perm %= f;
            d
        });
        let k = (1..7).filter(|k| free >> k & 1 != 0).nth(d).unwrap_or(1);
        free &= !(1 << k);
        regs[NUMBER[k]] = read_at(top - 8 - 8 * (count - i));
    }
    regs[SP] = top;
    regs[IP] = read_at(top - 8);
}

#[unsafe(naked)]
pub unsafe extern "C" fn install(regs: *const Regs) -> ! {
    std::arch::naked_asm!(
        "mov rax, [rdi]",
        "mov rdx, [rdi+8]",
        "mov rbx, [rdi+24]",
        "mov rsi, [rdi+32]",
        "mov rbp, [rdi+48]",
        "mov r8, [rdi+64]",
        "mov r9, [rdi+72]",
        "mov r10, [rdi+80]",
        "mov r11, [rdi+56]",
        "mov r12, [rdi+96]",
        "mov r13, [rdi+104]",
        "mov r14, [rdi+112]",
        "mov r15, [rdi+120]",
        "mov rcx, [rdi+128]",
        "mov rdi, [rdi+40]",
        "mov rsp, r11",
        "jmp rcx"
    )
}

macro_rules! entry {
    ($n:ident, $f:path) => {
        std::arch::global_asm!(
            ".text",
            concat!(".globl ", stringify!($n)),
            concat!(".hidden ", stringify!($n)),
            concat!(".type ", stringify!($n), ",@function"),
            concat!(stringify!($n), ":"),
            "sub rsp, 152",
            "mov [rsp], rax",
            "mov [rsp+8], rdx",
            "mov [rsp+16], rcx",
            "mov [rsp+24], rbx",
            "mov [rsp+32], rsi",
            "mov [rsp+40], rdi",
            "mov [rsp+48], rbp",
            "lea rcx, [rsp+160]",
            "mov [rsp+56], rcx",
            "mov [rsp+64], r8",
            "mov [rsp+72], r9",
            "mov [rsp+80], r10",
            "mov [rsp+88], r11",
            "mov [rsp+96], r12",
            "mov [rsp+104], r13",
            "mov [rsp+112], r14",
            "mov [rsp+120], r15",
            "mov rcx, [rsp+152]",
            "mov [rsp+128], rcx",
            "mov rcx, rsp",
            "call {f}",
            "add rsp, 152",
            "ret",
            concat!(".size ", stringify!($n), ", .-", stringify!($n)),
            f = sym $f
        );
    };
}

macro_rules! same {
    ($n:ident, $f:path) => {
        std::arch::global_asm!(
            ".text",
            concat!(".globl ", stringify!($n)),
            concat!(".hidden ", stringify!($n)),
            concat!(".type ", stringify!($n), ",@function"),
            concat!(stringify!($n), ": jmp {f}"),
            concat!(".size ", stringify!($n), ", .-", stringify!($n)),
            f = sym $f
        );
    };
}

pub(crate) use {entry, same};
