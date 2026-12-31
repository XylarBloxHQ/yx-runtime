use std::arch::naked_asm;
use std::ffi::c_int;

use super::{signal, text};
use crate::mac::system::fail;
use crate::util::*;

macro_rules! save {
    ($after:literal) => {
        concat!(
            "mov [rdi], rbx\n",
            "mov [rdi+8], rbp\n",
            "lea rax, [rsp+8]\n",
            "mov [rdi+16], rax\n",
            "mov [rdi+24], r12\n",
            "mov [rdi+32], r13\n",
            "mov [rdi+40], r14\n",
            "mov [rdi+48], r15\n",
            "mov rax, [rsp]\n",
            "mov [rdi+56], rax\n",
            "stmxcsr [rdi+64]\n",
            "fnstcw [rdi+68]\n",
            $after
        )
    };
}

#[unsafe(naked)]
unsafe extern "C" fn plain_setjmp(b: usize) -> c_int {
    naked_asm!(save!("mov dword ptr [rdi+76], 0\nxor eax, eax\nret"))
}

#[unsafe(naked)]
unsafe extern "C" fn full_setjmp(b: usize) -> c_int {
    naked_asm!(save!("sub rsp, 8\ncall {f}\nadd rsp, 8\nxor eax, eax\nret"), f = sym keep_mask)
}

#[unsafe(naked)]
unsafe extern "C" fn sigsetjmp(b: usize, m: c_int) -> c_int {
    naked_asm!("test esi, esi", "jz {a}", "jmp {b}", a = sym plain_setjmp, b = sym full_setjmp)
}

unsafe extern "C" fn keep_mask(b: usize) {
    write_at(b + 72, signal::mask(1, None).unwrap_or(0));
    write_at(b + 76, 1u32);
}

unsafe extern "C" fn longjmp(b: usize, value: c_int) -> ! {
    if read_at::<u32>(b + 76) == 1 {
        let _ = signal::mask(3, Some(read_at(b + 72)));
    }
    jump(b, value)
}

unsafe extern "C" fn plain_longjmp(b: usize, v: c_int) -> ! {
    jump(b, v)
}

#[unsafe(naked)]
unsafe extern "C" fn jump(b: usize, value: c_int) -> ! {
    naked_asm!(
        "mov eax, esi",
        "test eax, eax",
        "jne 2f",
        "inc eax",
        "2:",
        "mov rbx, [rdi]",
        "mov rbp, [rdi+8]",
        "mov r12, [rdi+24]",
        "mov r13, [rdi+32]",
        "mov r14, [rdi+40]",
        "mov r15, [rdi+48]",
        "ldmxcsr [rdi+64]",
        "fldcw [rdi+68]",
        "mov rsp, [rdi+16]",
        "jmp [rdi+56]"
    )
}

#[unsafe(naked)]
unsafe extern "C" fn getcontext(u: usize) -> c_int {
    naked_asm!(
        "mov qword ptr [rdi+72], 0",
        "mov [rdi+80], rbx",
        "mov [rdi+88], rcx",
        "mov [rdi+96], rdx",
        "mov [rdi+104], rdi",
        "mov [rdi+112], rsi",
        "mov [rdi+120], rbp",
        "lea rax, [rsp+8]",
        "mov [rdi+128], rax",
        "mov [rdi+136], r8",
        "mov [rdi+144], r9",
        "mov [rdi+152], r10",
        "mov [rdi+160], r11",
        "mov [rdi+168], r12",
        "mov [rdi+176], r13",
        "mov [rdi+184], r14",
        "mov [rdi+192], r15",
        "mov rax, [rsp]",
        "mov [rdi+200], rax",
        "pushfq",
        "pop qword ptr [rdi+208]",
        "fnstcw [rdi+248]",
        "stmxcsr [rdi+272]",
        "sub rsp, 8",
        "call {f}",
        "add rsp, 8",
        "xor eax, eax",
        "ret",
        f = sym context_head
    )
}

unsafe extern "C" fn context_head(u: usize) {
    write_at(u, 0u32);
    write_at(u + 4, signal::mask(1, None).unwrap_or(0));
    write_at(u + 32, 0usize);
    write_at(u + 40, 712usize);
    write_at(u + 48, u + 56);
}

unsafe extern "C" fn setcontext(u: usize) -> c_int {
    let _ = signal::mask(3, Some(read_at(u + 4)));
    let m: usize = read_at(u + 48);
    restore(if m == 0 { u } else { m - 56 })
}

#[unsafe(naked)]
unsafe extern "C" fn restore(u: usize) -> ! {
    naked_asm!(
        "fldcw [rdi+248]",
        "ldmxcsr [rdi+272]",
        "mov rsp, [rdi+128]",
        "push qword ptr [rdi+200]",
        "mov rax, [rdi+72]",
        "mov rbx, [rdi+80]",
        "mov rcx, [rdi+88]",
        "mov rdx, [rdi+96]",
        "mov rsi, [rdi+112]",
        "mov rbp, [rdi+120]",
        "mov r8, [rdi+136]",
        "mov r9, [rdi+144]",
        "mov r10, [rdi+152]",
        "mov r11, [rdi+160]",
        "mov r12, [rdi+168]",
        "mov r13, [rdi+176]",
        "mov r14, [rdi+184]",
        "mov r15, [rdi+192]",
        "mov rdi, [rdi+104]",
        "ret"
    )
}

#[unsafe(naked)]
unsafe extern "C" fn context_end() {
    naked_asm!("mov rdi, rbx", "and rsp, -16", "call {f}", "ud2", f = sym context_next)
}

unsafe extern "C" fn context_next(link: usize) {
    if link != 0 {
        setcontext(link);
    }
    crate::mac::system::quit(0)
}

#[unsafe(naked)]
unsafe extern "C" fn makecontext(u: usize, f: usize, count: c_int) {
    naked_asm!(
        "push r9",
        "push r8",
        "push rcx",
        "mov rcx, rsp",
        "lea r8, [rsp+32]",
        "sub rsp, 16",
        "call {f}",
        "add rsp, 40",
        "ret",
        f = sym make
    )
}

unsafe extern "C" fn make(u: usize, f: usize, count: c_int, regs: usize, more: usize) {
    let n = count.max(0) as usize;
    let arg = |i: usize| {
        if i < 3 {
            read_at::<usize>(regs + i * 8)
        } else {
            read_at(more + (i - 3) * 8)
        }
    };
    let top = (read_at::<usize>(u + 8) + read_at::<usize>(u + 16)) & !15;
    let over = n.saturating_sub(6);
    let sp = ((top - over * 8) & !15) - 8;
    write_at(sp, context_end as *const () as usize);
    for i in 0..over {
        write_at(sp + 8 + i * 8, arg(6 + i));
    }
    for (i, o) in [104, 112, 96, 88, 136, 144]
        .iter()
        .enumerate()
        .take(n.min(6))
    {
        write_at(u + o, arg(i));
    }
    write_at(u + 80, read_at::<usize>(u + 32));
    write_at(u + 120, 0usize);
    write_at(u + 128, sp);
    write_at(u + 200, f);
}

#[unsafe(naked)]
unsafe extern "C" fn swapcontext(o: usize, count: usize) -> c_int {
    naked_asm!(
        "push rdi",
        "push rsi",
        "sub rsp, 8",
        "call {g}",
        "add rsp, 8",
        "pop rsi",
        "pop rdi",
        "lea rax, [rsp+8]",
        "mov [rdi+128], rax",
        "mov rax, [rsp]",
        "mov [rdi+200], rax",
        "mov rdi, rsi",
        "jmp {s}",
        g = sym getcontext,
        s = sym setcontext
    )
}

#[unsafe(naked)]
unsafe extern "C" fn backtrace(b: usize, n: c_int) -> c_int {
    naked_asm!("mov rdx, rbp", "mov rcx, [rsp]", "jmp {f}", f = sym trace)
}

unsafe extern "C" fn trace(b: *mut usize, count: c_int, mut fp: usize, pc: usize) -> c_int {
    let mut k = 0;
    let mut a = pc;
    while k < count && a > 0x1000 {
        *b.add(k as usize) = a;
        k += 1;
        if fp & 7 != 0 || fp < 0x1000 {
            break;
        }
        let next: usize = read_at(fp);
        a = read_at(fp + 8);
        if next <= fp || next - fp > 1 << 23 {
            if k < count && a > 0x1000 && next == 0 {
                *b.add(k as usize) = a;
                k += 1;
            }
            break;
        }
        fp = next;
    }
    k
}

unsafe extern "C" fn backtrace_symbols(b: *const usize, count: c_int) -> usize {
    let n = count.max(0) as usize;
    let lines: Vec<String> = (0..n)
        .map(|i| {
            let a = *b.add(i);
            let mut d = [0usize; 4];
            let ok = crate::mac::system::dladdr(a, &mut d) != 0;
            let s = |pointer: usize| {
                if pointer == 0 {
                    String::new()
                } else {
                    astr(pointer as *const u8)
                }
            };
            let file = if ok { s(d[0]) } else { "???".into() };
            let (name, from) = if ok && d[2] != 0 {
                (s(d[2]), d[3])
            } else {
                (format!("{:#x}", d[1]), d[1])
            };
            format!(
                "{i:<3} {:<35} {a:#018x} {name} + {}",
                file.rsplit('/').next().unwrap(),
                a.wrapping_sub(from)
            )
        })
        .collect();
    let o = crate::mac::malloc(n * 8 + lines.iter().map(|x| x.len() + 1).sum::<usize>()) as usize;
    if o == 0 {
        return 0;
    }
    let mut at = o + n * 8;
    for (i, x) in lines.iter().enumerate() {
        write_at(o + i * 8, at);
        put_ansi(x, at as *mut u8, x.len() as u32 + 1);
        at += x.len() + 1;
    }
    o
}

unsafe extern "C" fn backtrace_symbols_fd(b: *const usize, count: c_int, f: c_int) {
    let p = backtrace_symbols(b, count);
    if p == 0 {
        return;
    }
    for i in 0..count.max(0) as usize {
        let t = astr(read_at::<*const u8>(p + i * 8)) + "\n";
        crate::sys::write(f, t.as_ptr() as *const _, t.len());
    }
    crate::mac::free(p as _);
}

macro_rules! variadic {
    ($n:ident, $gp:literal, $reg:literal, $to:path) => {
        #[unsafe(naked)]
        pub unsafe extern "C" fn $n() {
            naked_asm!(
                "sub rsp, 216",
                "mov [rsp+32], rdi",
                "mov [rsp+40], rsi",
                "mov [rsp+48], rdx",
                "mov [rsp+56], rcx",
                "mov [rsp+64], r8",
                "mov [rsp+72], r9",
                "test al, al",
                "je 2f",
                "movaps [rsp+80], xmm0",
                "movaps [rsp+96], xmm1",
                "movaps [rsp+112], xmm2",
                "movaps [rsp+128], xmm3",
                "movaps [rsp+144], xmm4",
                "movaps [rsp+160], xmm5",
                "movaps [rsp+176], xmm6",
                "movaps [rsp+192], xmm7",
                "2:",
                concat!("mov dword ptr [rsp], ", $gp),
                "mov dword ptr [rsp+4], 48",
                "lea rax, [rsp+224]",
                "mov [rsp+8], rax",
                "lea rax, [rsp+32]",
                "mov [rsp+16], rax",
                concat!("mov ", $reg, ", rsp"),
                "call {f}",
                "add rsp, 216",
                "ret",
                f = sym $to
            )
        }
    };
}
variadic!(asprintf, "16", "rdx", text::vasprintf);
variadic!(sscanf_l, "24", "rcx", text::vsscanf_l);
variadic!(snprintf_l, "32", "r8", text::vsnprintf_l);
variadic!(fprintf, "16", "rdx", text::vfprintf);
variadic!(fscanf, "16", "rdx", text::vfscanf);
variadic!(sprintf_chk, "32", "r8", text::__vsprintf_chk);
variadic!(snprintf_chk, "40", "r9", text::__vsnprintf_chk);
variadic!(syslog, "16", "rdx", text::vsyslog);

pub fn list(map: &mut std::collections::HashMap<&'static str, usize>) {
    let _ = fail;
    for (name, f) in [
        ("_setjmp", plain_setjmp as *const ()),
        ("setjmp", full_setjmp as *const ()),
        ("sigsetjmp", sigsetjmp as *const ()),
        ("longjmp", longjmp as *const ()),
        ("siglongjmp", longjmp as *const ()),
        ("_longjmp", plain_longjmp as *const ()),
        ("getcontext", getcontext as *const ()),
        ("setcontext", setcontext as *const ()),
        ("makecontext", makecontext as *const ()),
        ("swapcontext", swapcontext as *const ()),
        ("backtrace", backtrace as *const ()),
        ("backtrace_symbols", backtrace_symbols as *const ()),
        ("backtrace_symbols_fd", backtrace_symbols_fd as *const ()),
        ("asprintf", asprintf as *const ()),
        ("sscanf_l", sscanf_l as *const ()),
        ("snprintf_l", snprintf_l as *const ()),
        ("fprintf", fprintf as *const ()),
        ("fscanf", fscanf as *const ()),
        ("__sprintf_chk", sprintf_chk as *const ()),
        ("__snprintf_chk", snprintf_chk as *const ()),
        ("syslog", syslog as *const ()),
    ] {
        map.insert(name, f as usize);
    }
}
