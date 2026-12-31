use std::arch::naked_asm;
use std::cell::RefCell;
use std::ffi::c_int;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering::*;
use std::sync::Mutex;

use super::pe;
use crate::apis;
use crate::sys::*;
use crate::util::*;

const RAX: usize = 0x78;
const RSP: usize = 0x98;
const RIP: usize = 0xf8;
const XMM: usize = 0x1a0;
const UNWINDING: u32 = 2;
const TARGET: u32 = 0x20;

#[repr(C, align(16))]
#[derive(Clone, Copy)]
pub struct Ctx([u8; 0x4d0]);

impl Ctx {
    unsafe fn get(&self, o: usize) -> usize {
        read_at(self.0.as_ptr() as usize + o)
    }

    unsafe fn set(&mut self, o: usize, v: usize) {
        write_at(self.0.as_mut_ptr() as usize + o, v)
    }
}

#[repr(C)]
pub struct Rec {
    code: u32,
    flags: u32,
    next: usize,
    addr: usize,
    param_count: u32,
    pad: u32,
    info: [usize; 15],
}

#[repr(C)]
struct Disp {
    program_counter: usize,
    base: usize,
    function_entry: usize,
    frame: usize,
    target: usize,
    ctx: *mut Ctx,
    handler: usize,
    data: usize,
    hist: usize,
    scope: u32,
    fill: u32,
}

type Handler = unsafe extern "win64" fn(*mut Rec, usize, *mut Ctx, *mut Disp) -> i32;

thread_local! {
    static BRIDGES: RefCell<Vec<(usize, *mut Ctx)>> = const { RefCell::new(Vec::new()) };
}

static VECTORED: Mutex<Vec<usize>> = Mutex::new(Vec::new());
static FILTER: AtomicUsize = AtomicUsize::new(0);
static DYNAMIC: Mutex<Vec<(usize, usize, usize)>> = Mutex::new(Vec::new());

#[inline(always)]
fn stack_pointer() -> usize {
    let s;
    unsafe { std::arch::asm!("mov {}, rsp", out(reg) s, options(nomem, nostack)) };
    s
}

#[inline(never)]
unsafe fn bridged<T>(context: *mut Ctx, f: impl FnOnce() -> T) -> T {
    let mark = 0u64;
    let at = &mark as *const _ as usize;
    let here = stack_pointer();
    BRIDGES.with(|b| {
        let mut b = b.borrow_mut();
        b.retain(|x| x.0 > here && x.0 != at);
        b.push((at, context));
    });
    let r = f();
    BRIDGES.with(|b| b.borrow_mut().retain(|x| x.0 != at));
    std::hint::black_box(&mark);
    r
}

unsafe fn hop(context: &mut Ctx) -> bool {
    let s = context.get(RSP);
    match BRIDGES.with(|b| {
        b.borrow()
            .iter()
            .filter(|x| x.0 >= s)
            .min_by_key(|x| x.0)
            .copied()
    }) {
        Some((_, p)) if p != context as *mut Ctx => {
            *context = *p;
            true
        }
        _ => false,
    }
}

unsafe fn search(t: usize, count: usize, rva: u32) -> usize {
    let (mut lo, mut hi) = (0, count);
    while lo < hi {
        let m = (lo + hi) / 2;
        let e = t + m * 12;
        if rva < read_at(e) {
            hi = m
        } else if rva >= read_at(e + 4) {
            lo = m + 1
        } else {
            return e;
        }
    }
    0
}

unsafe fn lookup(pc: usize) -> Option<(usize, usize)> {
    if let Some(m) = pe::module_at(pc) {
        return Some((m.base, search(m.pdata.0, m.pdata.1, (pc - m.base) as u32)));
    }
    for (t, n, b) in DYNAMIC.lock().unwrap().iter() {
        if pc >= *b && pc - b < u32::MAX as usize {
            let e = search(*t, *n, (pc - b) as u32);
            if e != 0 {
                return Some((*b, e));
            }
        }
    }
    None
}

unsafe fn step(
    kind: u8,
    base: usize,
    pc: usize,
    fe: usize,
    context: &mut Ctx,
    data: &mut usize,
    frame: &mut usize,
) -> usize {
    *frame = context.get(RSP);
    if fe == 0 {
        let s = context.get(RSP);
        context.set(RIP, read_at(s));
        context.set(RSP, s + 8);
        return 0;
    }
    let off = pc - base - read_at::<u32>(fe) as usize;
    let mut u = base + read_at::<u32>(fe + 8) as usize;
    let mut first = true;
    let mut machine = false;
    loop {
        let (vf, prolog, count, fr) = (
            read_at::<u8>(u),
            read_at::<u8>(u + 1) as usize,
            read_at::<u8>(u + 2) as usize,
            read_at::<u8>(u + 3) as usize,
        );
        let op = |i: usize| {
            (
                read_at::<u8>(u + 4 + i * 2) as usize,
                read_at::<u8>(u + 5 + i * 2) as usize,
            )
        };
        let w = |i: usize| read_at::<u16>(u + 4 + i * 2) as usize;
        let live = |o: usize| !first || off >= o;
        if fr & 15 != 0 && (live(prolog) || (0..count).any(|i| op(i).1 & 15 == 3 && live(op(i).0)))
        {
            *frame = context.get(RAX + (fr & 15) * 8) - (fr >> 4) * 16;
        }
        let mut i = 0;
        while i < count {
            let (at, o) = op(i);
            let (o, x) = (o & 15, o >> 4);
            let on = live(at);
            let mut len = 1;
            match o {
                0 => {
                    if on {
                        let s = context.get(RSP);
                        context.set(RAX + x * 8, read_at(s));
                        context.set(RSP, s + 8);
                    }
                }
                1 => {
                    len = 2 + x;
                    if on {
                        let k = if x == 0 {
                            w(i + 1) * 8
                        } else {
                            w(i + 1) | w(i + 2) << 16
                        };
                        context.set(RSP, context.get(RSP) + k);
                    }
                }
                2 => {
                    if on {
                        context.set(RSP, context.get(RSP) + x * 8 + 8)
                    }
                }
                3 => {
                    if on {
                        context.set(RSP, *frame)
                    }
                }
                4 | 5 => {
                    len = o - 2;
                    if on {
                        let k = if o == 4 {
                            w(i + 1) * 8
                        } else {
                            w(i + 1) | w(i + 2) << 16
                        };
                        context.set(RAX + x * 8, read_at(*frame + k));
                    }
                }
                6 => len = 2,
                7 => len = 3,
                8 | 9 => {
                    len = o - 6;
                    if on {
                        let k = if o == 8 {
                            w(i + 1) * 16
                        } else {
                            w(i + 1) | w(i + 2) << 16
                        };
                        write_at(
                            context.0.as_mut_ptr() as usize + XMM + x * 16,
                            read_at::<u128>(*frame + k),
                        );
                    }
                }
                10 => {
                    if on {
                        let s = context.get(RSP) + x * 8;
                        context.set(RIP, read_at(s));
                        context.set(RSP, read_at(s + 24));
                        machine = true;
                    }
                }
                _ => {}
            }
            i += len;
        }
        let tail = u + 4 + ((count + 1) & !1) * 2;
        if vf >> 3 & 4 != 0 {
            u = base + read_at::<u32>(tail + 8) as usize;
            first = false;
            continue;
        }
        if !machine {
            let s = context.get(RSP);
            context.set(RIP, read_at(s));
            context.set(RSP, s + 8);
        }
        if vf >> 3 & kind != 0 && live(prolog) {
            *data = tail + 4;
            return base + read_at::<u32>(tail) as usize;
        }
        return 0;
    }
}

unsafe fn dispatch(record: *mut Rec, orig: *mut Ctx) -> bool {
    let ptrs = [record as usize, orig as usize];
    for f in VECTORED.lock().unwrap().clone() {
        if std::mem::transmute::<usize, extern "win64" fn(*const usize) -> i32>(f)(ptrs.as_ptr())
            == -1
        {
            return true;
        }
    }
    let mut context = *orig;
    for _ in 0..100_000 {
        let pc = context.get(RIP);
        let Some((base, fe)) = lookup(pc) else {
            if hop(&mut context) {
                continue;
            }
            return false;
        };
        let (mut data, mut frame) = (0, 0);
        let h = step(1, base, pc, fe, &mut context, &mut data, &mut frame);
        if h != 0 {
            let mut dispatcher = Disp {
                program_counter: pc,
                base,
                function_entry: fe,
                frame,
                target: 0,
                ctx: &mut context,
                handler: h,
                data,
                hist: 0,
                scope: 0,
                fill: 0,
            };
            if bridged(orig, || {
                std::mem::transmute::<usize, Handler>(h)(record, frame, orig, &mut dispatcher)
            }) == 0
            {
                return true;
            }
        }
    }
    false
}

unsafe extern "win64" fn unwind(
    frame: usize,
    target: usize,
    record: *mut Rec,
    ret: usize,
    start: *mut Ctx,
    out: *mut Ctx,
) -> ! {
    let mut own = Rec {
        code: 0xC000_0027,
        flags: 0,
        next: 0,
        addr: (*start).get(RIP),
        param_count: 0,
        pad: 0,
        info: [0; 15],
    };
    let r = if record.is_null() {
        &mut own as *mut Rec
    } else {
        record
    };
    (*r).flags |= UNWINDING | if frame == 0 { 4 } else { 0 };
    let mut context = *start;
    loop {
        let pc = context.get(RIP);
        let Some((base, fe)) = lookup(pc) else {
            if hop(&mut context) {
                continue;
            }
            fatal(r, "the stack could not be unwound")
        };
        let mut new = context;
        let (mut data, mut est) = (0, 0);
        let h = step(2, base, pc, fe, &mut new, &mut data, &mut est);
        if h != 0 {
            if est == frame {
                (*r).flags |= TARGET;
            }
            context.set(RAX, ret);
            let p: *mut Ctx = &mut context;
            let mut dispatcher = Disp {
                program_counter: pc,
                base,
                function_entry: fe,
                frame: est,
                target,
                ctx: p,
                handler: h,
                data,
                hist: 0,
                scope: 0,
                fill: 0,
            };
            bridged(p, || {
                std::mem::transmute::<usize, Handler>(h)(r, est, p, &mut dispatcher)
            });
        }
        if fe != 0 && est == frame {
            break;
        }
        if frame != 0 && est > frame {
            fatal(r, "the handler's place on the stack was missed");
        }
        context = new;
    }
    context.set(RAX, ret);
    context.set(RIP, target);
    if !out.is_null() {
        *out = context;
    }
    resume(&mut context, r)
}

unsafe extern "win64" fn resume(context: *mut Ctx, record: *const Rec) -> ! {
    if !record.is_null() && (*record).code == 0x8000_0029 && (*record).param_count > 0 {
        let f =
            std::mem::transmute::<usize, extern "win64" fn(*const Rec) -> usize>((*record).info[0]);
        let to = bridged(context, || f(record));
        (*context).set(RIP, to);
    }
    load(context)
}

fn place(pc: usize) -> String {
    pe::module_at(pc).map_or(format!("{pc:#x}"), |m| {
        format!("{}+{:#x}", m.name, pc - m.base)
    })
}

unsafe fn fatal(record: *const Rec, why: &str) -> ! {
    crate::windows::crt::flush_all();
    let name = match (*record).code {
        0xC000_0005 => " (bad memory access)",
        0xC000_0094 => " (division by zero)",
        0xC000_001D => " (illegal instruction)",
        0x8000_0003 => " (breakpoint)",
        0xE06D_7363 | 0x2047_4343 => " (C++ or Rust exception)",
        _ => "",
    };
    eprintln!(
        "yx: the program crashed: {:#010x}{name} at {}: {why}",
        (*record).code,
        place((*record).addr)
    );
    _exit(((*record).code & 0xff).max(1) as i32)
}

unsafe fn raise(record: *mut Rec, context: *mut Ctx) -> ! {
    if dispatch(record, context) {
        load(context)
    }
    let filter = FILTER.load(SeqCst);
    if filter != 0 {
        let p = [record as usize, context as usize];
        let value = std::mem::transmute::<usize, extern "win64" fn(*const usize) -> i32>(filter)(
            p.as_ptr(),
        );
        if value == -1 {
            load(context)
        }
        if value == 1 {
            crate::windows::crt::flush_all();
            _exit(((*record).code & 0xff).max(1) as i32)
        }
    }
    fatal(record, "nothing handled it")
}

unsafe extern "win64" fn raise_impl(
    code: u32,
    flags: u32,
    count: u32,
    args: *const usize,
    context: *mut Ctx,
) -> ! {
    let mut record = Rec {
        code,
        flags: flags & 1,
        next: 0,
        addr: (*context).get(RIP),
        param_count: if args.is_null() { 0 } else { count.min(15) },
        pad: 0,
        info: [0; 15],
    };
    for i in 0..record.param_count as usize {
        record.info[i] = *args.add(i);
    }
    raise(&mut record, context)
}

macro_rules! save {
    ($b:literal) => {
        concat!(
            "mov [",
            $b,
            "+0x78], rax\n",
            "mov [",
            $b,
            "+0x80], rcx\n",
            "mov [",
            $b,
            "+0x88], rdx\n",
            "mov [",
            $b,
            "+0x90], rbx\n",
            "mov [",
            $b,
            "+0xa0], rbp\n",
            "mov [",
            $b,
            "+0xa8], rsi\n",
            "mov [",
            $b,
            "+0xb0], rdi\n",
            "mov [",
            $b,
            "+0xb8], r8\n",
            "mov [",
            $b,
            "+0xc0], r9\n",
            "mov [",
            $b,
            "+0xc8], r10\n",
            "mov [",
            $b,
            "+0xd0], r11\n",
            "mov [",
            $b,
            "+0xd8], r12\n",
            "mov [",
            $b,
            "+0xe0], r13\n",
            "mov [",
            $b,
            "+0xe8], r14\n",
            "mov [",
            $b,
            "+0xf0], r15\n",
            "mov dword ptr [",
            $b,
            "+0x30], 0x10000b\n",
            "stmxcsr [",
            $b,
            "+0x34]\n",
            "stmxcsr [",
            $b,
            "+0x118]\n",
            "movups [",
            $b,
            "+0x1a0], xmm0\n",
            "movups [",
            $b,
            "+0x1b0], xmm1\n",
            "movups [",
            $b,
            "+0x1c0], xmm2\n",
            "movups [",
            $b,
            "+0x1d0], xmm3\n",
            "movups [",
            $b,
            "+0x1e0], xmm4\n",
            "movups [",
            $b,
            "+0x1f0], xmm5\n",
            "movups [",
            $b,
            "+0x200], xmm6\n",
            "movups [",
            $b,
            "+0x210], xmm7\n",
            "movups [",
            $b,
            "+0x220], xmm8\n",
            "movups [",
            $b,
            "+0x230], xmm9\n",
            "movups [",
            $b,
            "+0x240], xmm10\n",
            "movups [",
            $b,
            "+0x250], xmm11\n",
            "movups [",
            $b,
            "+0x260], xmm12\n",
            "movups [",
            $b,
            "+0x270], xmm13\n",
            "movups [",
            $b,
            "+0x280], xmm14\n",
            "movups [",
            $b,
            "+0x290], xmm15\n",
        )
    };
}

#[unsafe(naked)]
unsafe extern "win64" fn capture(context: *mut Ctx) {
    naked_asm!(
        save!("rcx"),
        "mov rax, [rsp]",
        "mov [rcx+0xf8], rax",
        "lea rax, [rsp+8]",
        "mov [rcx+0x98], rax",
        "mov rax, [rcx+0x78]",
        "ret"
    )
}

#[unsafe(naked)]
unsafe extern "win64" fn raise_entry(code: u32, flags: u32, count: u32, args: *const usize) {
    naked_asm!(
        "sub rsp, 0x508",
        save!("rsp+0x30"),
        "mov rax, [rsp+0x508]",
        "mov [rsp+0x128], rax",
        "lea rax, [rsp+0x510]",
        "mov [rsp+0xc8], rax",
        "lea rax, [rsp+0x30]",
        "mov [rsp+0x20], rax",
        "call {f}",
        "ud2",
        f = sym raise_impl
    )
}

#[unsafe(naked)]
unsafe extern "win64" fn unwind_entry(
    frame: usize,
    target: usize,
    record: *mut Rec,
    ret: usize,
    out: *mut Ctx,
    hist: usize,
) {
    naked_asm!(
        "sub rsp, 0x508",
        save!("rsp+0x30"),
        "mov rax, [rsp+0x508]",
        "mov [rsp+0x128], rax",
        "lea rax, [rsp+0x510]",
        "mov [rsp+0xc8], rax",
        "lea rax, [rsp+0x30]",
        "mov [rsp+0x20], rax",
        "mov rax, [rsp+0x530]",
        "mov [rsp+0x28], rax",
        "call {f}",
        "ud2",
        f = sym unwind
    )
}

#[unsafe(naked)]
unsafe extern "win64" fn load(context: *mut Ctx) -> ! {
    naked_asm!(
        "mov rax, [rcx+0x98]",
        "sub rax, 8",
        "mov rdx, [rcx+0xf8]",
        "mov [rax], rdx",
        "mov [rcx+0x98], rax",
        "ldmxcsr [rcx+0x34]",
        "movups xmm0, [rcx+0x1a0]",
        "movups xmm1, [rcx+0x1b0]",
        "movups xmm2, [rcx+0x1c0]",
        "movups xmm3, [rcx+0x1d0]",
        "movups xmm4, [rcx+0x1e0]",
        "movups xmm5, [rcx+0x1f0]",
        "movups xmm6, [rcx+0x200]",
        "movups xmm7, [rcx+0x210]",
        "movups xmm8, [rcx+0x220]",
        "movups xmm9, [rcx+0x230]",
        "movups xmm10, [rcx+0x240]",
        "movups xmm11, [rcx+0x250]",
        "movups xmm12, [rcx+0x260]",
        "movups xmm13, [rcx+0x270]",
        "movups xmm14, [rcx+0x280]",
        "movups xmm15, [rcx+0x290]",
        "mov rax, [rcx+0x78]",
        "mov rdx, [rcx+0x88]",
        "mov rbx, [rcx+0x90]",
        "mov rbp, [rcx+0xa0]",
        "mov rsi, [rcx+0xa8]",
        "mov rdi, [rcx+0xb0]",
        "mov r8, [rcx+0xb8]",
        "mov r9, [rcx+0xc0]",
        "mov r10, [rcx+0xc8]",
        "mov r11, [rcx+0xd0]",
        "mov r12, [rcx+0xd8]",
        "mov r13, [rcx+0xe0]",
        "mov r14, [rcx+0xe8]",
        "mov r15, [rcx+0xf0]",
        "mov rsp, [rcx+0x98]",
        "mov rcx, [rcx+0x80]",
        "ret"
    )
}

unsafe extern "win64" fn fault(r: *mut Rec, c: *mut Ctx) -> ! {
    raise(r, c)
}

unsafe extern "C" fn on_signal(s: c_int, info: *const u8, uc: *mut u8) {
    let g = uc as usize + 40;
    let reg = |i: usize| read_at::<usize>(g + i * 8);
    let (pc, sp) = (reg(16), reg(15));
    let addr: usize = read_at(info as usize + 16);
    let (code, number) = match s {
        11 | 7 => (0xC000_0005u32, 2),
        8 => (0xC000_0094, 0),
        4 => (0xC000_001D, 0),
        _ => (0x8000_0003, 0),
    };
    let pc = if s == 5 { pc - 1 } else { pc };
    if pe::module_at(pc).is_none() && lookup(pc).is_none() {
        crate::windows::crt::flush_all();
        eprintln!(
            "yx: the runtime itself crashed (signal {s}, address {addr:#x}, code {pc:#x}, {:#x} \
             from its start)",
            pc.wrapping_sub(crate::sys::own_base())
        );
        _exit(134)
    }
    let at = (sp - 128 - 0x4d0 - 0x100) & !15;
    let (context, r) = (at as *mut Ctx, at + 0x4d0);
    std::ptr::write_bytes(at as *mut u8, 0, 0x4d0 + 0x98);
    let c = &mut *context;
    for (i, o) in [
        0xb8, 0xc0, 0xc8, 0xd0, 0xd8, 0xe0, 0xe8, 0xf0, 0xb0, 0xa8, 0xa0, 0x90, 0x88, 0x78, 0x80,
        0x98,
    ]
    .iter()
    .enumerate()
    {
        c.set(*o, reg(i));
    }
    c.set(RIP, pc);
    let fp: usize = read_at(g + 184);
    let b = at;
    write_at(b + 0x30, 0x10000bu32);
    write_at(b + 0x34, read_at::<u32>(fp + 24));
    std::ptr::copy_nonoverlapping(fp as *const u8, (b + 0x100) as *mut u8, 512);
    write_at(b + 0x44, reg(17) as u32);
    write_at(r, code);
    write_at(r + 0x10, pc);
    write_at(r + 0x18, number as u32);
    write_at(r + 0x20, {
        let e = reg(19);
        if e & 16 != 0 {
            8usize
        } else {
            e >> 1 & 1
        }
    });
    write_at(r + 0x28, addr);
    let new = at - 0x28;
    write_at(g + 15 * 8, new);
    write_at(g + 16 * 8, fault as *const () as usize);
    write_at(g + 14 * 8, r);
    write_at(g + 12 * 8, at);
}

pub unsafe fn init() {
    let action = SigAction {
        handler: on_signal as *const () as usize,
        mask: [0; 16],
        flags: 0x4800_0004u32 as i32,
        restorer: 0,
    };
    for s in [4, 5, 7, 8, 11] {
        sigaction(s, &action, std::ptr::null_mut());
    }
}

mod plain {
    use super::*;

    apis! {
        fn SetUnhandledExceptionFilter(f: usize) -> usize {
            FILTER.swap(f, SeqCst)
        }

        fn UnhandledExceptionFilter(p: usize) -> i32 {
            1
        }

        fn AddVectoredExceptionHandler(first: u32, f: usize) -> usize {
            let mut v = VECTORED.lock().unwrap();
            if first != 0 {
                v.insert(0, f)
            } else {
                v.push(f)
            }
            f
        }

        fn RemoveVectoredExceptionHandler(f: usize) -> u32 {
            VECTORED.lock().unwrap().retain(|x| *x != f);
            1
        }

        fn RtlLookupFunctionEntry(pc: usize, base: *mut usize, h: usize) -> usize {
            match lookup(pc) {
                Some((b, e)) => {
                    *base = b;
                    e
                }
                None => 0,
            }
        }

        fn RtlVirtualUnwind(
            kind: u32,
            base: usize,
            pc: usize,
            fe: usize,
            c: *mut Ctx,
            data: *mut usize,
            frame: *mut usize,
            p: usize,
        ) -> usize {
            step(kind as u8, base, pc, fe, &mut *c, &mut *data, &mut *frame)
        }

        fn RtlAddFunctionTable(t: usize, n: u32, b: usize) -> u8 {
            DYNAMIC.lock().unwrap().push((t, n as usize, b));
            1
        }

        fn RtlDeleteFunctionTable(t: usize) -> u8 {
            DYNAMIC.lock().unwrap().retain(|x| x.0 != t);
            1
        }

        fn RtlPcToFileHeader(pc: usize, b: *mut usize) -> usize {
            let m = pe::module_at(pc).map_or(0, |m| m.base);
            *b = m;
            m
        }

        fn __C_specific_handler(r: *mut Rec, frame: usize, c: *mut Ctx, d: *mut Disp) -> i32 {
            let dispatcher = &mut *d;
            let (pc, count) = ((dispatcher.program_counter - dispatcher.base) as u32, read_at::<u32>(dispatcher.data));
            let e = |i: u32| {
                let p = dispatcher.data + 4 + i as usize * 16;
                (
                    read_at::<u32>(p),
                    read_at::<u32>(p + 4),
                    read_at::<u32>(p + 8) as usize,
                    read_at::<u32>(p + 12) as usize,
                )
            };
            for i in dispatcher.scope..count {
                let (b, end, h, j) = e(i);
                if pc < b || pc >= end {
                    continue;
                }
                if (*r).flags & 6 != 0 {
                    if (*r).flags & TARGET != 0
                        && (dispatcher.target - dispatcher.base) as u32 >= b
                        && ((dispatcher.target - dispatcher.base) as u32) < end
                    {
                        break;
                    }
                    if j == 0 {
                        dispatcher.scope = i + 1;
                        std::mem::transmute::<usize, extern "win64" fn(i32, usize)>(dispatcher.base + h)(
                            1, frame,
                        );
                    } else if (dispatcher.target - dispatcher.base) == j {
                        break;
                    }
                } else if j != 0 {
                    let p = [r as usize, c as usize];
                    let value = if h == 1 {
                        1
                    } else {
                        std::mem::transmute::<usize, extern "win64" fn(*const usize, usize) -> i32>(
                            dispatcher.base + h,
                        )(p.as_ptr(), frame)
                    };
                    if value < 0 {
                        return 0;
                    }
                    if value > 0 {
                        let mut here = Ctx([0; 0x4d0]);
                        here.set(RSP, stack_pointer());
                        unwind(
                            frame,
                            dispatcher.base + j,
                            r,
                            (*r).code as usize,
                            &mut here,
                            std::ptr::null_mut(),
                        )
                    }
                }
            }
            1
        }
    }
}

pub fn table(map: &mut std::collections::HashMap<&'static str, usize>) {
    plain::table(map);
    for (name, f) in [
        ("RaiseException", raise_entry as *const () as usize),
        ("RtlRaiseException", 0),
        ("RtlCaptureContext", capture as *const () as usize),
        ("RtlUnwindEx", unwind_entry as *const () as usize),
        ("RtlRestoreContext", resume as *const () as usize),
    ] {
        if f != 0 {
            map.insert(name, f);
        }
    }
}
