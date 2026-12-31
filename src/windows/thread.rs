use std::ffi::c_void;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering::*;
use std::sync::{Arc, Mutex};

use crate::sys::*;
use crate::util::*;
use crate::windows::objects::{Kind, Obj};
use crate::windows::pe;

pub const TEB_SIZE: usize = 0x4000;
const TLS_ARRAY: usize = 0x3000;
pub const SLOTS: usize = 0x1480;
pub const FLS: usize = 0x2000;

static PEB: AtomicUsize = AtomicUsize::new(0);

pub static FLS_CALLBACKS: Mutex<Vec<Option<usize>>> = Mutex::new(Vec::new());

thread_local! {
    static SELF: std::cell::RefCell<Option<Arc<Obj>>> = const { std::cell::RefCell::new(None) };
}

pub fn teb() -> usize {
    let t;
    unsafe { std::arch::asm!("mov {}, gs:[0x30]", out(reg) t, options(nostack, readonly)) };
    t
}

pub fn peb() -> usize {
    PEB.load(Relaxed)
}

pub fn set_error(e: u32) {
    unsafe { write_at(teb() + 0x68, e) }
}

pub fn last_error() -> u32 {
    unsafe { read_at(teb() + 0x68) }
}

pub fn current() -> Option<Arc<Obj>> {
    SELF.with(|s| s.borrow().clone())
}

pub unsafe fn init_process() {
    let p = calloc(1, 0x1000) as usize;
    PEB.store(p, Relaxed);
    write_at(p + 0x10, pe::main_module().base);
    write_at(p + 0x30, 0x10000usize);
    write_at(p + 0x20, calloc(1, 0x500) as usize);
    write_at(p + 0x18, calloc(1, 0x100) as usize);
    write_at(
        p + 0xb8,
        std::thread::available_parallelism().map_or(1, |n| n.get()) as u32,
    );
    write_at(p + 0x118, 10u32);
    write_at(p + 0x11c, 0u32);
    write_at(p + 0x120, 22631u16);
}

unsafe fn init(stack: usize) {
    let pointer = calloc(1, TEB_SIZE) as usize;
    let here = &pointer as *const _ as usize;
    write_at(pointer + 8, (here + 0xffff) & !0xffff);
    write_at(pointer + 0x10, here.saturating_sub(stack - 0x10000));
    write_at(pointer + 0x1478, here.saturating_sub(stack - 0x10000));
    write_at(pointer + 0x30, pointer);
    write_at(pointer + 0x40, getpid() as usize);
    write_at(pointer + 0x48, gettid() as usize);
    write_at(pointer + 0x58, pointer + TLS_ARRAY);
    write_at(pointer + 0x60, peb());
    set_gs(pointer);
    for m in pe::modules() {
        add_tls(m);
    }

    let s = StackT {
        sp: mmap(
            std::ptr::null_mut(),
            0x20000,
            PROT_RW,
            MAP_PRIVATE_ANON,
            -1,
            0,
        ),
        flags: 0,
        size: 0x20000,
    };
    sigaltstack(&s, std::ptr::null_mut());
}

pub unsafe fn add_tls(module: &pe::Module) {
    if let Some(x) = module.tls {
        let b = calloc(1, x.len + x.zero + 64) as usize;
        std::ptr::copy_nonoverlapping(x.start as *const u8, b as *mut u8, x.len);
        write_at(teb() + TLS_ARRAY + x.index as usize * 8, b);
    }
}

pub unsafe fn notify(module: &pe::Module, why: u32) {
    if let Some(tls) = module.tls {
        let mut callbacks = tls.callbacks;
        while callbacks != 0 {
            let f: usize = read_at(callbacks);
            if f == 0 {
                break;
            }
            std::mem::transmute::<usize, extern "win64" fn(usize, u32, usize)>(f)(
                module.base,
                why,
                0,
            );
            callbacks += 8;
        }
    }
    if module.is_dll && module.entry != 0 {
        std::mem::transmute::<usize, extern "win64" fn(usize, u32, usize) -> i32>(module.entry)(
            module.base,
            why,
            (why < 2) as usize,
        );
    }
}

pub unsafe fn run_main(module: &'static pe::Module) -> ! {
    let stack = module.stack.max(8 << 20);
    init_process();
    std::thread::Builder::new()
        .stack_size(stack + 0x20000)
        .spawn(move || {
            init(stack);
            SELF.with(|object| {
                *object.borrow_mut() = Some(Obj::new(Kind::Thread {
                    tid: gettid(),
                    exit: AtomicUsize::new(259),
                }))
            });
            for d in pe::modules().iter().rev() {
                notify(d, 1);
            }
            let r =
                std::mem::transmute::<usize, extern "win64" fn(usize) -> u32>(module.entry)(peb());
            crate::windows::crt::exit_process(r)
        })
        .unwrap();
    loop {
        std::thread::park();
    }
}

pub unsafe fn spawn(start: usize, arg: usize, stack: usize, suspended: bool) -> Arc<Obj> {
    let stack = stack.max(pe::main_module().stack).max(1 << 20);
    let (sender, receiver) = std::sync::mpsc::channel();
    let gate = Arc::new((Mutex::new(suspended as i32), std::sync::Condvar::new()));
    let g = gate.clone();
    std::thread::Builder::new()
        .stack_size(stack + 0x20000)
        .spawn(move || {
            init(stack);
            let object = Obj::new(Kind::Thread {
                tid: gettid(),
                exit: AtomicUsize::new(259),
            });
            *object.gate.lock().unwrap() = Some(g.clone());
            SELF.with(|s| *s.borrow_mut() = Some(object.clone()));
            sender.send(object).unwrap();
            drop(sender);
            {
                let mut n = g.0.lock().unwrap();
                while *n > 0 {
                    n = g.1.wait(n).unwrap();
                }
            }
            for m in pe::modules() {
                notify(m, 2);
            }
            let r = std::mem::transmute::<usize, extern "win64" fn(usize) -> u32>(start)(arg);
            cleanup(r)
        })
        .unwrap();
    receiver.recv().unwrap()
}

pub unsafe fn end(code: u32) -> ! {
    cleanup(code);
    exit_thread()
}

unsafe fn cleanup(code: u32) {
    let callbacks = FLS_CALLBACKS.lock().unwrap().clone();
    for (i, f) in callbacks.iter().enumerate() {
        let v: usize = read_at(teb() + FLS + i * 8);
        if let (Some(f), true) = (*f, v != 0) {
            if f != 0 {
                write_at(teb() + FLS + i * 8, 0usize);
                std::mem::transmute::<usize, extern "win64" fn(usize)>(f)(v);
            }
        }
    }
    for m in pe::modules() {
        notify(m, 3);
    }
    crate::windows::gui::thread_gone(gettid());
    if let Some(object) = SELF.with(|s| s.borrow_mut().take()) {
        if let Kind::Thread { exit, .. } = &object.kind {
            exit.store(code as usize, SeqCst);
        }
        object.signal();
    }
    let (t, ar) = (teb(), TLS_ARRAY);
    for module in pe::modules() {
        if let Some(x) = module.tls {
            free(read_at::<usize>(t + ar + x.index as usize * 8) as *mut c_void);
        }
    }
}
