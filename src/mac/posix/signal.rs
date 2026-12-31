use crate::order::*;
use std::ffi::c_int;
use std::sync::atomic::{AtomicI32, AtomicU32, AtomicUsize};
use std::sync::{Mutex, OnceLock};

use crate::mac::cpu::block;
use crate::mac::cpu::signals::{self, MACHINE, MACHINE_SIZE, MASK as LINUX_MASK};
use crate::mac::system::{fail, to_mac, OWN_STACK};
use crate::sys::{self, SigAction, StackT};
use crate::util::*;

mod c {
    use std::ffi::c_int;

    extern "C" {
        pub fn raise(s: c_int) -> c_int;
        pub fn kill(p: c_int, s: c_int) -> c_int;
        pub fn strsignal(s: c_int) -> *const u8;
        pub fn pthread_sigmask(h: c_int, a: *const [u64; 16], o: *mut [u64; 16]) -> c_int;
        pub fn waitpid(p: c_int, s: *mut c_int, o: c_int) -> c_int;
        pub fn wait4(p: c_int, s: *mut c_int, o: c_int, r: *mut [i64; 18]) -> c_int;
    }
}

const MAP: [i32; 32] = [
    0, 1, 2, 3, 4, 5, 6, 16, 8, 9, 7, 11, 31, 13, 14, 15, 23, 19, 20, 18, 17, 21, 22, 29, 24, 25,
    26, 27, 28, 30, 10, 12,
];

pub fn to_linux(s: i32) -> i32 {
    MAP.get(s as usize).copied().unwrap_or(-1)
}

pub fn from_linux(s: i32) -> i32 {
    MAP.iter().position(|x| *x == s).map_or(s, |k| k as i32)
}

#[cfg(target_os = "freebsd")]
fn from_host(s: i32) -> i32 {
    s
}

#[cfg(target_os = "linux")]
fn from_host(s: i32) -> i32 {
    from_linux(s)
}

#[cfg(target_os = "freebsd")]
fn to_host(s: i32) -> i32 {
    s
}

#[cfg(target_os = "linux")]
fn to_host(s: i32) -> i32 {
    to_linux(s)
}

pub fn set_to_linux(m: u32) -> u64 {
    (1..32)
        .filter(|s| m >> (s - 1) & 1 != 0)
        .map(|s| 1u64 << (MAP[s] - 1))
        .filter(|bit| bit & signals::NEVER_BLOCKED == 0)
        .sum()
}

fn set_from_linux(l: u64) -> u32 {
    (1..32)
        .filter(|s| l >> (MAP[*s] - 1) & 1 != 0)
        .map(|s| 1u32 << (s - 1))
        .sum()
}

pub fn status(s: i32) -> i32 {
    if s == 0xffff {
        0x137f
    } else if s & 0x7f == 0x7f {
        0x7f | from_host(s >> 8 & 0xff) << 8
    } else if s & 0x7f != 0 {
        s & !0x7f | from_host(s & 0x7f)
    } else {
        s
    }
}

static HANDLER: [AtomicUsize; 32] = [const { AtomicUsize::new(0) }; 32];
static MASK: [AtomicU32; 32] = [const { AtomicU32::new(0) }; 32];
static FLAGS: [AtomicU32; 32] = [const { AtomicU32::new(0) }; 32];

static WATCH: [(AtomicI32, AtomicI32); 16] =
    [const { (AtomicI32::new(0), AtomicI32::new(-1)) }; 16];

const INTERRUPT: i32 = 2;
const TERMINATE: i32 = 15;

static END_BELL: AtomicI32 = AtomicI32::new(-1);

pub fn ring_when_asked_to_end(bell: i32) {
    END_BELL.store(bell, Release);
}

fn asked_to_end_from_outside(m: i32, sender: i32) -> bool {
    matches!(m, INTERRUPT | TERMINATE) && sender != unsafe { sys::getpid() }
}

static BEFORE: Mutex<[Option<(usize, i32)>; 32]> = Mutex::new([None; 32]);

fn wanted(m: usize) -> bool {
    HANDLER[m].load(Acquire) > 1
}

pub fn has(m: i32) -> bool {
    wanted(m as usize)
}

fn watched(m: i32) -> bool {
    WATCH.iter().any(|w| w.0.load(Acquire) == m)
}

unsafe fn apply(l: i32) {
    if l < 1 || l > 31 {
        return;
    }
    let m = from_linux(l) as usize;
    let mut old = BEFORE.lock().unwrap();
    let zero = || SigAction {
        handler: 0,
        mask: [0; 16],
        flags: 0,
        restorer: 0,
    };
    let before = *old[l as usize].get_or_insert_with(|| {
        let mut a = zero();
        sys::sigaction(l, std::ptr::null(), &mut a);
        (a.handler, a.flags & !0x0400_0000)
    });

    let ours = wanted(m)
        || cfg!(target_os = "linux") && matches!(l, 7 | 11) && (wanted(10) || wanted(11))
        || watched(m as i32);
    let mut action = zero();
    if ours {
        let f = if wanted(m) || !matches!(l, 7 | 11) {
            m
        } else {
            21 - m
        };
        let flag = FLAGS[f].load(Acquire);
        action.handler = deliver as *const () as usize;
        action.mask[0] = set_to_linux(MASK[f].load(Acquire));
        action.flags = 4 | [
            (1, 0x0800_0000),
            (2, 0x1000_0000),
            (8, 1),
            (16, 0x4000_0000),
            (32, 2),
        ]
        .iter()
        .filter(|x| flag & x.0 != 0)
        .map(|x| x.1)
        .sum::<i32>();
        #[cfg(target_os = "freebsd")]
        if flag & 4 != 0 {
            action.flags |= i32::MIN;
        }
        if signals::NEEDS_OWN_STACK {
            const ON_OWN_STACK: i32 = 0x0800_0000;
            const MAY_NEST: i32 = 0x4000_0000;
            action.flags |= ON_OWN_STACK | if l == 11 { MAY_NEST } else { 0 };
        }
    } else if HANDLER[m].load(Acquire) == 1 {
        action.handler = 1;
    } else if matches!(l, 4 | 5 | 7 | 8 | 11) {
        (action.handler, action.flags) = before;
    }
    sys::sigaction(l, &action, std::ptr::null_mut());
}

unsafe fn set(m: i32, h: usize, mask: u32, flags: u32) {
    let index = m as usize;
    MASK[index].store(mask, Release);
    FLAGS[index].store(flags, Release);
    HANDLER[index].store(h, Release);
    if cfg!(target_os = "linux") && matches!(m, 10 | 11) {
        apply(7);
        apply(11);
    } else {
        apply(MAP[index]);
    }
}

pub fn watch(m: i32, fd: i32) {
    for w in &WATCH {
        if w.0.load(Acquire) == 0 {
            w.1.store(fd, Release);
            w.0.store(m, Release);
            break;
        }
    }
    unsafe {
        apply(to_linux(m));
    }
}

pub fn unwatch(m: i32, fd: i32) {
    for w in &WATCH {
        if w.0.load(Acquire) == m && w.1.load(Acquire) == fd {
            w.0.store(0, Release);
        }
    }
    unsafe {
        apply(to_linux(m));
    }
}

const CONTEXT_SIZE: usize = MACHINE + MACHINE_SIZE;

#[repr(align(16))]
struct Context([u8; CONTEXT_SIZE]);

#[cfg(target_os = "linux")]
unsafe extern "C" fn deliver(l: c_int, info: usize, uc: usize) {
    if signals::repair(l, info, uc) {
        return;
    }
    let error = sys::errno();
    let mut m = from_linux(l);
    let code: i32 = read_at(info + 8);
    for w in &WATCH {
        if w.0.load(Acquire) == m {
            sys::ring(w.1.load(Acquire));
        }
    }
    if matches!(l, 7 | 11) {
        let first = if l == 7 || code == 2 { 10 } else { 11 };
        m = if wanted(first as usize) {
            first
        } else {
            21 - first
        };
    }
    let h = HANDLER[m as usize].load(Acquire);
    let flag = FLAGS[m as usize].load(Acquire);
    if h < 2 {
        if h == 0 && !watched(m) || matches!(l, 4 | 5 | 7 | 8 | 11) {
            let b = BEFORE
                .try_lock()
                .ok()
                .and_then(|b| b[l as usize])
                .unwrap_or((0, 0));
            sys::sigaction(
                l,
                &SigAction {
                    handler: b.0,
                    mask: [0; 16],
                    flags: b.1,
                    restorer: 0,
                },
                std::ptr::null_mut(),
            );
            if code <= 0 {
                c::raise(l);
            }
        } else if h == 0 && !matches!(m, 16 | 19 | 20 | 23 | 28 | 29) {
            sys::sigaction(
                l,
                &SigAction {
                    handler: 0,
                    mask: [0; 16],
                    flags: 0,
                    restorer: 0,
                },
                std::ptr::null_mut(),
            );
            c::raise(l);
        }
        return;
    }
    if flag & 4 != 0 {
        HANDLER[m as usize].store(0, Release);
    }
    if asked_to_end_from_outside(m, read_at(info + 16)) {
        sys::ring(END_BELL.load(Acquire));
    }

    let mut i = [0u64; 13];
    let p = i.as_mut_ptr() as usize;
    write_at(p, m);
    write_at(
        p + 8,
        if code <= 0 {
            0x10001
        } else if l == 8 {
            [0, 7, 8, 1, 2, 3, 4, 5, 6][code.min(8) as usize]
        } else {
            code
        },
    );
    if matches!(l, 4 | 5 | 7 | 8 | 11) {
        write_at(p + 24, read_at::<usize>(info + 16));
    } else {
        write_at(p + 12, read_at::<[i32; 2]>(info + 16));
        if l == 17 {
            write_at(p + 20, status(read_at(info + 24)));
        } else {
            write_at(p + 32, read_at::<u64>(info + 24));
        }
    }

    let mut u = Context([0; CONTEXT_SIZE]);
    let q = u.0.as_mut_ptr() as usize;
    let mc = q + MACHINE;
    write_at(q + 4, set_from_linux(read_at(uc + LINUX_MASK)));
    write_at(q + 8, read_at::<[u64; 1]>(uc + 16));
    write_at(q + 16, read_at::<u64>(uc + 32));
    write_at(q + 40, MACHINE_SIZE);
    write_at(q + 48, mc);
    signals::to_mac(uc, mc);
    std::mem::transmute::<usize, extern "C" fn(c_int, usize, usize)>(h)(m, p, q);

    signals::to_linux(mc, uc);
    write_at(
        uc + LINUX_MASK,
        set_to_linux(read_at(q + 4)) | read_at::<u64>(uc + LINUX_MASK) & !set_to_linux(!0),
    );
    *errno_at() = error;
}

#[cfg(target_os = "freebsd")]
unsafe fn read_mask(mask: &libc::sigset_t) -> u32 {
    (1..32)
        .filter(|&signal| libc::sigismember(mask, signal) == 1)
        .fold(0, |mask, signal| mask | (1 << (signal - 1)))
}

#[cfg(target_os = "freebsd")]
unsafe fn put_mask(mask: &mut libc::sigset_t, value: u32) {
    for signal in 1..32 {
        if value & (1 << (signal - 1)) != 0 {
            libc::sigaddset(mask, signal);
        } else {
            libc::sigdelset(mask, signal);
        }
    }
}

#[cfg(all(target_os = "freebsd", target_arch = "x86_64"))]
unsafe extern "C" fn deliver(signal: c_int, info: usize, context: usize) {
    if !(1..32).contains(&signal) {
        return;
    }
    let error = sys::errno();
    let logical = to_linux(signal);
    for watch in &WATCH {
        if watch.0.load(Acquire) == signal {
            sys::ring(watch.1.load(Acquire));
        }
    }
    let h = HANDLER[signal as usize].load(Acquire);
    let flag = FLAGS[signal as usize].load(Acquire);
    const SI_USER: c_int = 0x10001;
    let info = &*(info as *const libc::siginfo_t);
    let fault = matches!(
        signal,
        libc::SIGILL | libc::SIGTRAP | libc::SIGFPE | libc::SIGBUS | libc::SIGSEGV
    );
    if h < 2 {
        if h == 0 && !watched(signal) || fault {
            let previous = BEFORE
                .try_lock()
                .ok()
                .and_then(|actions| actions[logical as usize])
                .unwrap_or((0, 0));
            sys::sigaction(
                logical,
                &SigAction {
                    handler: previous.0,
                    flags: previous.1,
                    mask: [0; 16],
                    restorer: 0,
                },
                std::ptr::null_mut(),
            );
            if !fault || info.si_code == SI_USER {
                c::raise(signal);
            }
        }
        *errno_at() = error;
        return;
    }
    if flag & 4 != 0 {
        HANDLER[signal as usize].store(0, Release);
    }
    if asked_to_end_from_outside(signal, info.si_pid()) {
        sys::ring(END_BELL.load(Acquire));
    }
    let mut guest_info = [0u64; 13];
    let p = guest_info.as_mut_ptr() as usize;
    write_at(
        p,
        [
            signal,
            info.si_errno,
            if info.si_code == SI_USER {
                0x10001
            } else {
                info.si_code
            },
        ],
    );
    if fault {
        write_at(p + 24, info.si_addr() as usize);
    } else {
        write_at(p + 12, [info.si_pid() as u32, info.si_uid()]);
        if signal == libc::SIGCHLD {
            write_at(p + 20, info.si_status());
        }
    }
    let native = &mut *(context as *mut libc::ucontext_t);
    let mut guest = Context([0; CONTEXT_SIZE]);
    let q = guest.0.as_mut_ptr() as usize;
    let m = q + MACHINE;
    write_at(q + 4, read_mask(&native.uc_sigmask));
    write_at(q + 8, native.uc_stack.ss_sp as usize);
    write_at(q + 16, native.uc_stack.ss_size);
    write_at(q + 24, native.uc_stack.ss_flags);
    write_at(q + 40, MACHINE_SIZE);
    write_at(q + 48, m);
    signals::to_mac(context, m);
    std::mem::transmute::<usize, extern "C" fn(c_int, usize, usize)>(h)(signal, p, q);
    signals::to_linux(m, context);
    put_mask(
        &mut (*(context as *mut libc::ucontext_t)).uc_sigmask,
        read_at(q + 4),
    );
    *errno_at() = error;
}

unsafe fn errno_at() -> *mut c_int {
    extern "C" {
        #[cfg_attr(target_os = "freebsd", link_name = "__error")]
        fn __errno_location() -> *mut c_int;
    }
    __errno_location()
}

#[cfg(target_os = "freebsd")]
pub unsafe fn mask(how: i32, new: Option<u32>) -> Result<u32, i32> {
    if new.is_some() && !(1..=3).contains(&how) {
        return Err(22);
    }
    let mut current = std::mem::zeroed::<libc::sigset_t>();
    let mut old = std::mem::zeroed::<libc::sigset_t>();
    let next = if let Some(new) = new {
        put_mask(&mut current, new);
        &raw const current
    } else {
        std::ptr::null()
    };
    let error = libc::pthread_sigmask(how, next, &mut old);
    if error != 0 {
        Err(to_mac(error))
    } else {
        Ok(read_mask(&old))
    }
}

#[cfg(target_os = "linux")]
pub unsafe fn mask(how: i32, new: Option<u32>) -> Result<u32, i32> {
    let (n, mut o) = (
        new.map(|n| {
            let mut s = [0u64; 16];
            s[0] = set_to_linux(n);
            s
        }),
        [0u64; 16],
    );
    if new.is_some() && !(1..=3).contains(&how) {
        return Err(22);
    }
    let how = if new.is_some() { how - 1 } else { 0 };
    let result = c::pthread_sigmask(how, n.as_ref().map_or(std::ptr::null(), |n| n), &mut o);
    if result != 0 {
        Err(to_mac(result))
    } else {
        Ok(set_from_linux(o[0]))
    }
}

pub unsafe fn use_own_stack() {
    const SIZE: usize = 1 << 17;
    let place = block::current() + OWN_STACK;
    if read_at::<usize>(place) == 0 {
        write_at(place, sys::aligned_alloc(4096, SIZE));
    }
    let stack = StackT {
        sp: read_at(place),
        flags: 0,
        size: SIZE,
    };
    sys::sigaltstack(&stack, std::ptr::null_mut());
}

pub unsafe fn drop_own_stack() {
    const OFF: i32 = 2;
    let stack = StackT {
        sp: std::ptr::null_mut(),
        flags: OFF,
        size: 0,
    };
    sys::sigaltstack(&stack, std::ptr::null_mut());
    sys::free(read_at(block::current() + OWN_STACK));
}

crate::apis_c! {
    fn sigaction(s: c_int, a: usize, o: usize) -> c_int {
        if !(1..32).contains(&s) || a != 0 && matches!(s, 9 | 17) {
            return fail(22);
        }
        let index = s as usize;
        if o != 0 {
            write_at(o, HANDLER[index].load(Acquire));
            write_at(o + 8, MASK[index].load(Acquire));
            write_at(o + 12, FLAGS[index].load(Acquire));
        }
        if a != 0 {
            set(s, read_at(a), read_at(a + 8), read_at(a + 12));
        }
        0
    }

    fn signal(s: c_int, h: usize) -> isize {
        if !(1..32).contains(&s) || matches!(s, 9 | 17) {
            return fail(22) as isize;
        }
        let o = HANDLER[s as usize].load(Acquire);
        set(s, h, 0, 2);
        o as isize
    }

    fn siginterrupt(s: c_int, on: c_int) -> c_int {
        if !(1..32).contains(&s) {
            return fail(22);
        }
        let index = s as usize;
        let flag = FLAGS[index].load(Acquire);
        set(
            s,
            HANDLER[index].load(Acquire),
            MASK[index].load(Acquire),
            if on != 0 { flag & !2 } else { flag | 2 },
        );
        0
    }

    fn sigaltstack(a: usize, o: usize) -> c_int {
        let stack = (a != 0).then(|| StackT {
            sp: read_at(a),
            flags: if read_at::<i32>(a + 16) & 4 != 0 { 2 } else { 0 },
            size: read_at(a + 8),
        });
        let mut old = StackT {
            sp: std::ptr::null_mut(),
            flags: 0,
            size: 0,
        };
        if signals::NEEDS_OWN_STACK && stack.as_ref().is_some_and(|stack| stack.flags == 2) {
            use_own_stack();
            return 0;
        }
        let result = sys::sigaltstack(stack.as_ref().map_or(std::ptr::null(), |n| n), &mut old);
        if result == 0 && o != 0 {
            write_at(o, old.sp);
            write_at(o + 8, old.size);
            write_at(
                o + 16,
                old.flags & 1 | if old.flags & 2 != 0 { 4 } else { 0 },
            );
        }
        result
    }

    fn sigprocmask(h: c_int, a: *const u32, o: *mut u32) -> c_int {
        match mask(h, a.as_ref().copied()) {
            Ok(mask) => {
                if !o.is_null() {
                    *o = mask;
                }
                0
            }
            Err(e) => fail(e),
        }
    }

    fn pthread_sigmask(h: c_int, a: *const u32, o: *mut u32) -> c_int {
        match mask(h, a.as_ref().copied()) {
            Ok(mask) => {
                if !o.is_null() {
                    *o = mask;
                }
                0
            }
            Err(e) => e,
        }
    }

    fn sigemptyset(s: *mut u32) -> c_int {
        *s = 0;
        0
    }

    fn sigfillset(s: *mut u32) -> c_int {
        *s = !0;
        0
    }

    fn sigaddset(s: *mut u32, n: c_int) -> c_int {
        if !(1..=32).contains(&n) {
            return fail(22);
        }
        *s |= 1 << (n - 1);
        0
    }

    fn sigdelset(s: *mut u32, n: c_int) -> c_int {
        if !(1..=32).contains(&n) {
            return fail(22);
        }
        *s &= !(1 << (n - 1));
        0
    }

    fn sigismember(s: *const u32, n: c_int) -> c_int {
        if !(1..=32).contains(&n) {
            return fail(22);
        }
        (*s >> (n - 1) & 1) as c_int
    }

    fn raise(s: c_int) -> c_int {
        c::raise(to_host(s))
    }

    fn kill(p: c_int, s: c_int) -> c_int {
        if s == 0 {
            c::kill(p, 0)
        } else {
            c::kill(p, to_host(s))
        }
    }

    fn strsignal(s: c_int) -> usize {
        static T: [OnceLock<usize>; 32] = [const { OnceLock::new() }; 32];
        if !(1..32).contains(&s) {
            return c"Unknown signal".as_ptr() as usize;
        }
        *T[s as usize].get_or_init(|| {
            std::ffi::CString::new(format!("{}: {s}", astr(c::strsignal(to_host(s)))))
                .unwrap()
                .into_raw() as usize
        })
    }

    fn waitpid(p: c_int, s: *mut c_int, o: c_int) -> c_int {
        let mut l = 0;
        let result = c::waitpid(p, &mut l, o);
        if result > 0 && !s.is_null() {
            *s = status(l);
        }
        result
    }

    fn wait(s: *mut c_int) -> c_int {
        waitpid(-1, s, 0)
    }

    fn wait4(p: c_int, s: *mut c_int, o: c_int, u: usize) -> c_int {
        let (mut l, mut g) = (0, [0i64; 18]);
        let result = c::wait4(p, &mut l, o, &mut g);
        if result > 0 {
            if !s.is_null() {
                *s = status(l);
            }
            if u != 0 {
                super::info::put_usage(&g, u);
            }
        }
        result
    }
}
