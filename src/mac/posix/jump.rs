use std::ffi::c_int;

use crate::mac::cpu::jump::*;
use crate::util::*;

pub unsafe extern "C" fn context_next(link: usize) {
    if link != 0 {
        setcontext(link);
    }
    crate::mac::system::quit(0)
}

pub unsafe extern "C" fn trace(b: *mut usize, count: c_int, mut fp: usize, pc: usize) -> c_int {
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

pub fn list(map: &mut std::collections::HashMap<&'static str, usize>) {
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
