use std::collections::HashMap;
use std::ffi::c_int;
use std::sync::atomic::AtomicU32;
use std::sync::atomic::Ordering::*;
use std::sync::Mutex;
use std::time::Duration;

use crate::mac::objc::cell;
use crate::mac::system::{self, fail, sleep_on, tid, uptime};
use crate::sys;
use crate::util::*;

pub const TASK: u32 = 0x1000_0103;
pub const HOST: u32 = 0x1000_0203;
pub const CLOCK: u32 = 0x1000_0303;
pub const CALENDAR: u32 = 0x1000_0403;
pub const BOOTSTRAP: u32 = 0x1000_0503;
const SEMS: u32 = 0x2000_0000;

pub use super::ports::{event, waiting_port};
use super::ports::{fixed, kind, sleep, Msg, NEWS, PORTS};

#[repr(align(64))]
struct Sem {
    count: AtomicU32,
    waiters: AtomicU32,
    live: AtomicU32,
}

static SEM: [Sem; 8192] = [const {
    Sem {
        count: AtomicU32::new(0),
        waiters: AtomicU32::new(0),
        live: AtomicU32::new(0),
    }
}; 8192];

static FREE: Mutex<(u32, Vec<u32>)> = Mutex::new((0, vec![]));

fn sem(s: u32) -> Option<&'static Sem> {
    if s >> 28 != 2 {
        return None;
    }
    SEM.get((s & 0xfff_ffff) as usize)
        .filter(|s| s.live.load(Relaxed) != 0)
}

unsafe fn sem_down(s: u32, until: Option<u64>) -> c_int {
    let Some(x) = sem(s) else { return 15 };
    let take = || {
        x.count
            .try_update(SeqCst, SeqCst, |v| v.checked_sub(1))
            .is_ok()
    };
    if take() {
        return 0;
    }
    for _ in 0..100 {
        std::hint::spin_loop();
        if x.count.load(Relaxed) > 0 && take() {
            return 0;
        }
    }
    x.waiters.fetch_add(1, SeqCst);
    let result = loop {
        if x.live.load(SeqCst) != 1 {
            break 37;
        }
        if take() {
            break 0;
        }
        if !sleep_on(x.count.as_ptr() as usize, 0, until) {
            break if take() { 0 } else { 49 };
        }
    };
    if x.waiters.fetch_sub(1, SeqCst) == 1 && x.live.load(SeqCst) == 2 {
        sem_free(s);
    }
    result
}

unsafe fn sem_free(s: u32) {
    if let Some(x) = sem(s) {
        if x.live.compare_exchange(2, 0, SeqCst, SeqCst).is_ok() {
            FREE.lock().unwrap().1.push(s & 0xfff_ffff);
        }
    }
}

static STATE: Mutex<()> = Mutex::new(());
static DONE: AtomicU32 = AtomicU32::new(0);
static mut REGS: [u64; 24] = [0; 24];
static mut FLOATS: [u8; 512] = [0; 512];

unsafe extern "C" fn note(_: c_int, _: usize, uc: usize) {
    super::signal::state64(uc, &raw mut REGS as usize);
    let f: usize = read_at(uc + 224);
    if f != 0 {
        std::ptr::copy_nonoverlapping(f as *const u8, &raw mut FLOATS as *mut u8, 512);
    }
    DONE.store(1, SeqCst);
    sys::futex_wake(DONE.as_ptr() as usize, 1);
}

unsafe fn registers(t: u32) -> bool {
    const SIG: i32 = 47;

    static ON: std::sync::Once = std::sync::Once::new();
    ON.call_once(|| {
        sys::sigaction(
            SIG,
            &sys::SigAction {
                handler: note as *const () as usize,
                mask: [0; 16],
                flags: 0x1800_0004,
                restorer: 0,
            },
            std::ptr::null_mut(),
        );
    });
    DONE.store(0, SeqCst);
    if sys::syscall(234, sys::getpid() as i64, t as i64, SIG as i64) != 0 {
        return false;
    }
    let end = uptime() + 200_000_000;
    while DONE.load(SeqCst) == 0 {
        if !sleep_on(DONE.as_ptr() as usize, 0, Some(end)) {
            return false;
        }
    }
    true
}

fn thread_times(t: u32) -> Option<(u64, u64, char, String)> {
    let text = std::fs::read_to_string(format!("/proc/self/task/{t}/stat")).ok()?;
    let (a, b) = text.rsplit_once(") ")?;
    let list: Vec<&str> = b.split(' ').collect();
    let n = |i: usize| list.get(i).and_then(|x| x.parse::<u64>().ok()).unwrap_or(0) * 10_000;
    Some((
        n(11),
        n(12),
        list[0].chars().next()?,
        a.split_once('(')?.1.into(),
    ))
}

unsafe fn region(a: usize) -> Option<(usize, usize, i32, usize, bool)> {
    std::fs::read_to_string("/proc/self/maps")
        .ok()?
        .lines()
        .find_map(|line| {
            let mut words = line.split_whitespace();
            let (text, e) = words.next()?.split_once('-')?;
            let (s, e) = (
                usize::from_str_radix(text, 16).ok()?,
                usize::from_str_radix(e, 16).ok()?,
            );
            if e <= a {
                return None;
            }
            let bytes = words.next()?.as_bytes().to_vec();
            let off = usize::from_str_radix(words.next()?, 16).unwrap_or(0);
            Some((
                s,
                e,
                (bytes[0] == b'r') as i32
                    | ((bytes[1] == b'w') as i32) << 1
                    | ((bytes[2] == b'x') as i32) << 2,
                off,
                bytes[3] == b's',
            ))
        })
}

fn no_kernel(n: &str) -> c_int {
    crate::placeholder!("{n} is not possible here and answers with an error");
    5
}

crate::apis_c! {
    fn mach_task_self() -> u32 {
        TASK
    }

    fn mach_host_self() -> u32 {
        HOST
    }

    fn mach_thread_self() -> u32 {
        tid()
    }

    fn host_get_clock_service(h: u32, k: c_int, o: *mut u32) -> c_int {
        *o = if k == 0 { CLOCK } else { CALENDAR };
        0
    }

    fn clock_get_time(c: u32, o: *mut [u32; 2]) -> c_int {
        let mut t = [0i64; 2];
        crate::mac::ext::clock_gettime(if c == CALENDAR { 0 } else { 1 }, &mut t);
        *o = [t[0] as u32, t[1] as u32];
        0
    }

    fn mach_port_allocate(t: u32, k: u32, o: *mut u32) -> c_int {
        *o = PORTS.lock().unwrap().new(k == 3);
        0
    }

    fn mach_port_insert_right(t: u32, n: u32, p: u32, k: u32) -> c_int {
        if fixed(p) {
            return 0;
        }
        let mut ports = PORTS.lock().unwrap();
        match ports.map().get_mut(&p) {
            Some(x) => {
                x.sends += 1;
                0
            }
            None => 20,
        }
    }

    fn mach_port_extract_right(t: u32, n: u32, k: u32, o: *mut u32, ok: *mut u32) -> c_int {
        if !fixed(n) {
            match PORTS.lock().unwrap().map().get_mut(&n) {
                Some(x) => {
                    if matches!(k, 19 | 20) {
                        x.sends += 1;
                    }
                }
                None => return 15,
            }
        }
        *o = n;
        *ok = kind(k);
        0
    }

    fn mach_port_deallocate(t: u32, n: u32) -> c_int {
        if fixed(n) {
            return 0;
        }
        let mut ports = PORTS.lock().unwrap();
        if !ports.map().contains_key(&n) {
            return 15;
        }
        ports.unref(n, 1);
        0
    }

    fn mach_port_mod_refs(t: u32, n: u32, k: u32, d: c_int) -> c_int {
        if fixed(n) {
            return 0;
        }
        let mut ports = PORTS.lock().unwrap();
        let Some(x) = ports.map().get_mut(&n) else {
            return 15;
        };
        if matches!(k, 1 | 3) {
            if !x.recv && !x.set {
                return 17;
            }
            if d < 0 {
                ports.end(n);
            }
        } else if d < 0 {
            ports.unref(n, d.unsigned_abs());
        } else {
            x.sends = x.sends.saturating_add_signed(d);
        }
        0
    }

    fn mach_port_destroy(t: u32, n: u32) -> c_int {
        PORTS.lock().unwrap().end(n);
        0
    }

    fn mach_port_destruct(t: u32, n: u32, d: c_int, g: u64) -> c_int {
        PORTS.lock().unwrap().end(n);
        0
    }

    fn mach_port_get_refs(t: u32, n: u32, k: u32, o: *mut u32) -> c_int {
        if fixed(n) {
            *o = 1;
            return 0;
        }
        let mut ports = PORTS.lock().unwrap();
        match ports.map().get(&n) {
            Some(x) => {
                *o = match k {
                    0 if !x.once => x.sends,
                    2 if x.once => x.sends,
                    1 => x.recv as u32,
                    3 => x.set as u32,
                    _ => 0,
                };
                0
            }
            None => 15,
        }
    }

    fn mach_port_type(t: u32, n: u32, o: *mut u32) -> c_int {
        if fixed(n) {
            *o = 0x10000;
            return 0;
        }
        match PORTS.lock().unwrap().map().get(&n) {
            Some(x) => {
                *o = if x.set {
                    0x80000
                } else if x.recv {
                    0x20000 | if x.sends > 0 { 0x10000 } else { 0 }
                } else if x.once {
                    0x40000
                } else if x.out.is_some() || x.pid != 0 {
                    0x10000
                } else {
                    0x100000
                };
                0
            }
            None => 15,
        }
    }

    fn mach_port_insert_member(t: u32, n: u32, s: u32) -> c_int {
        let mut ports = PORTS.lock().unwrap();
        let map = ports.map();
        if !map.contains_key(&n) || !map.get(&s).is_some_and(|x| x.set) {
            return 15;
        }
        let x = map.get_mut(&n).unwrap();
        if x.inside == s {
            return 23;
        }
        x.inside = s;
        map.get_mut(&s).unwrap().members.push(n);
        ports.refresh();
        ports.mark(n);
        NEWS.notify_all();
        0
    }

    fn mach_port_extract_member(t: u32, count: u32, s: u32) -> c_int {
        let mut ports = PORTS.lock().unwrap();
        let map = ports.map();
        if let Some(x) = map.get_mut(&s) {
            x.members.retain(|q| *q != count);
        }
        if let Some(x) = map.get_mut(&count) {
            x.inside = 0;
        }
        ports.refresh();
        ports.mark(s);
        0
    }

    fn mach_port_move_member(t: u32, n: u32, s: u32) -> c_int {
        let old = PORTS.lock().unwrap().map().get(&n).map_or(0, |x| x.inside);
        if old != 0 {
            mach_port_extract_member(t, n, old);
        }
        if s == 0 {
            0
        } else {
            mach_port_insert_member(t, n, s)
        }
    }

    fn mach_port_request_notification(
        t: u32,
        n: u32,
        id: c_int,
        sync: u32,
        to: u32,
        k: u32,
        old: *mut u32,
    ) -> c_int {
        if !old.is_null() {
            *old = 0;
        }
        if fixed(n) {
            return 0;
        }
        let mut ports = PORTS.lock().unwrap();
        let Some(x) = ports.map().get_mut(&n) else {
            return 15;
        };
        let place = match id {
            70 if x.recv => &mut x.nosend,
            72 => &mut x.dead,
            _ => return 0,
        };
        let was = std::mem::replace(place, (to != 0).then_some(to));
        if let Some(y) = ports.map().get_mut(&to) {
            y.told = true;
        }
        if let (Some(o), false) = (was, old.is_null()) {
            *old = o;
        }
        if ports.remote {
            ports.refresh();
            if to != 0 {
                ports.pull(to);
                if id == 70 {
                    ports.no_senders(n);
                }
            }
        }
        0
    }

    fn mach_port_set_attributes(t: u32, n: u32, k: c_int, v: usize, c: u32) -> c_int {
        0
    }

    fn mach_msg(m: usize, o: u32, send: u32, cap: u32, from: u32, ms: u32, notify: u32) -> c_int {
        if o & 1 != 0 {
            let bits: u32 = read_at(m);
            let (to, reply): (u32, u32) = (read_at(m + 8), read_at(m + 12));
            let mut bytes = std::slice::from_raw_parts(m as *const u8, send.max(24) as usize).to_vec();
            let p = bytes.as_mut_ptr() as usize;
            let given = bits & 31;

            write_at(p, bits & 0x8000_0000 | bits >> 8 & 31 | kind(given) << 8);
            write_at(p + 4, bytes.len() as u32);
            write_at(p + 8, reply);
            write_at(p + 12, to);
            let mut ports = PORTS.lock().unwrap();
            let Some(x) = ports.map().get(&to).filter(|x| x.recv || x.out.is_some()) else {
                return 0x1000_0003;
            };
            if let Some(out) = x.out.clone() {
                let parcel = match ports.pack(&bytes) {
                    Ok(q) => q,
                    Err(e) => return e,
                };
                drop(ports);
                let error = parcel.send(&out, (o & 0x10 != 0).then_some(ms));
                if error != 0 {
                    return error;
                }
                ports = PORTS.lock().unwrap();
                ports.commit(parcel.acts);
                if matches!(given, 17 | 18) {
                    ports.unref(to, 1);
                }
            } else {
                ports.local(&mut bytes);
                ports.put(to, Msg { bytes: bytes, who: None });
                if given == 17 {
                    ports.unref(to, 1);
                }
            }
        }
        if o & 2 == 0 {
            return 0;
        }
        let end = (o & 0x100 != 0).then(|| uptime() + ms as u64 * 1_000_000);
        let mut ports = PORTS.lock().unwrap();
        loop {
            if ports.remote {
                ports.pull(from);
            }
            if !ports.map().get(&from).is_some_and(|x| x.recv || x.set) {
                return 0x1000_4002;
            }
            if let Some(q) = ports.pick(from) {
                let tail = match o >> 24 & 15 {
                    0 => 8,
                    1 => 12,
                    2 => 20,
                    3 => 52,
                    _ => 60,
                };
                let bytes = ports.map()[&q].queue[0].bytes.len();
                if bytes + tail > cap as usize {
                    if o & 4 != 0 {
                        write_at(m + 4, bytes as u32);
                        write_at(m + 12, q);
                    } else {
                        let x = ports.map().get_mut(&q).unwrap().queue.pop_front().unwrap();
                        ports.destroy(&x.bytes);
                        ports.mark(q);
                    }
                    return 0x1000_4004;
                }
                let Msg { bytes: data, who } = ports.map().get_mut(&q).unwrap().queue.pop_front().unwrap();
                ports.mark(q);
                drop(ports);
                std::ptr::copy_nonoverlapping(data.as_ptr(), m as *mut u8, bytes);
                let pointer = m + ((bytes + 3) & !3);
                let [pid, u, gr] = who.unwrap_or_else(|| ids().into());
                let mut list = [0u32; 15];
                list[1] = tail as u32;
                list[3..5].copy_from_slice(&[u, gr]);
                list[5..13].copy_from_slice(&[u, u, gr, u, gr, pid, 0, 1]);
                std::ptr::copy_nonoverlapping(list.as_ptr() as *const u8, pointer as *mut u8, tail);
                return 0;
            }
            let left = end.map(|e| e.saturating_sub(uptime()));
            if left == Some(0) {
                return 0x1000_4003;
            }
            if ports.far(from) {
                let Some(w) = ports.wait(from) else {
                    return 0x1000_4002;
                };
                drop(ports);
                sleep(
                    &w,
                    left.map_or(-1, |l| l.div_ceil(1_000_000).min(i32::MAX as u64) as i32),
                );
                ports = PORTS.lock().unwrap();
            } else {
                ports = match left {
                    None => NEWS.wait(ports).unwrap(),
                    Some(l) => NEWS.wait_timeout(ports, Duration::from_nanos(l)).unwrap().0,
                };
            }
        }
    }

    fn mach_msg_send(m: usize) -> c_int {
        mach_msg(m, 1, read_at(m + 4), 0, 0, 0, 0)
    }

    fn mach_msg_receive(m: usize) -> c_int {
        mach_msg(m, 2, 0, read_at(m + 4), read_at(m + 12), 0, 0)
    }

    fn mach_msg_destroy(m: usize) {
        let b =
            std::slice::from_raw_parts(m as *const u8, read_at::<u32>(m + 4).max(24) as usize).to_vec();
        PORTS.lock().unwrap().destroy(&b);
    }

    fn mig_get_reply_port() -> u32 {
        REPLY.with(|r| {
            if r.get() == 0 {
                r.set(PORTS.lock().unwrap().new(false));
            }
            r.get()
        })
    }

    fn mig_put_reply_port(p: u32) {}

    fn mig_dealloc_reply_port(p: u32) {
        let p = REPLY.with(|r| r.replace(0));
        PORTS.lock().unwrap().end(p);
    }

    fn voucher_mach_msg_set(m: usize) -> bool {
        false
    }

    fn bootstrap_check_in(b: u32, n: *const u8, o: *mut u32) -> c_int {
        let mut ports = PORTS.lock().unwrap();
        let p = ports.new(false);
        let error = ports.offer(&astr(n), p);
        if error != 0 {
            ports.end(p);
            return error;
        }
        *o = p;
        0
    }

    fn bootstrap_register(b: u32, n: *const u8, p: u32) -> c_int {
        let name = astr(n);
        let mut ports = PORTS.lock().unwrap();
        ports.withdraw(&name);
        if p != 0 {
            ports.offer(&name, p)
        } else {
            0
        }
    }

    fn bootstrap_look_up(b: u32, n: *const u8, o: *mut u32) -> c_int {
        match PORTS.lock().unwrap().look_up(&astr(n)) {
            Some(p) => {
                *o = p;
                0
            }
            None => {
                *o = 0;
                1102
            }
        }
    }

    fn bootstrap_strerror(e: c_int) -> usize {
        match e {
            0 => c"success",
            1100 => c"Permission denied",
            1102 => c"Unknown service name",
            1103 => c"Service active",
            _ => c"unknown error code",
        }
        .as_ptr() as usize
    }

    fn mach_error_string(e: c_int) -> usize {
        match e {
            0 => c"(os/kern) successful",
            1 => c"(os/kern) invalid address",
            2 => c"(os/kern) protection failure",
            3 => c"(os/kern) no space available",
            4 => c"(os/kern) invalid argument",
            5 => c"(os/kern) failure",
            6 => c"(os/kern) resource shortage",
            15 => c"(os/kern) invalid name",
            17 => c"(os/kern) invalid right",
            20 => c"(os/kern) invalid capability",
            46 => c"(os/kern) not supported",
            49 => c"(os/kern) operation timed out",
            0x1000_0003 => c"(ipc/send) invalid destination port",
            0x1000_4002 => c"(ipc/rcv) invalid name",
            0x1000_4003 => c"(ipc/rcv) timed out",
            0x1000_4004 => c"(ipc/rcv) msg too large",
            _ => c"unknown error code",
        }
        .as_ptr() as usize
    }

    fn mach_error_type(e: c_int) -> usize {
        c"(os/kern)".as_ptr() as usize
    }

    fn semaphore_create(t: u32, o: *mut u32, k: c_int, v: c_int) -> c_int {
        if v < 0 {
            return 4;
        }
        let i = {
            let mut free = FREE.lock().unwrap();
            match free.1.pop() {
                Some(i) => i,
                None if free.0 < 8192 => {
                    free.0 += 1;
                    free.0 - 1
                }
                None => return 6,
            }
        };
        let semaphore = &SEM[i as usize];
        semaphore.count.store(v as u32, SeqCst);
        semaphore.live.store(1, SeqCst);
        *o = SEMS | i;
        0
    }

    fn semaphore_destroy(t: u32, s: u32) -> c_int {
        let Some(x) = sem(s) else { return 15 };
        if x.live.compare_exchange(1, 2, SeqCst, SeqCst).is_err() {
            return 37;
        }
        x.count.fetch_add(0, SeqCst);
        sys::futex_wake(x.count.as_ptr() as usize, i32::MAX);
        if x.waiters.load(SeqCst) == 0 {
            sem_free(s);
        }
        0
    }

    fn semaphore_signal(s: u32) -> c_int {
        let Some(x) = sem(s) else { return 15 };
        x.count.fetch_add(1, SeqCst);
        if x.waiters.load(SeqCst) > 0 {
            sys::futex_wake(x.count.as_ptr() as usize, 1);
        }
        0
    }

    fn semaphore_signal_all(s: u32) -> c_int {
        let Some(x) = sem(s) else { return 15 };
        let n = x.waiters.load(SeqCst);
        if n > 0 {
            x.count.fetch_add(n, SeqCst);
            sys::futex_wake(x.count.as_ptr() as usize, i32::MAX);
        }
        0
    }

    fn semaphore_wait(s: u32) -> c_int {
        sem_down(s, None)
    }

    fn semaphore_timedwait(s: u32, t: u64) -> c_int {
        sem_down(
            s,
            Some(uptime() + (t & 0xffff_ffff) * 1_000_000_000 + (t >> 32)),
        )
    }

    fn semaphore_wait_signal(a: u32, b: u32) -> c_int {
        semaphore_signal(b);
        sem_down(a, None)
    }

    fn vm_allocate(t: u32, a: *mut usize, n: usize, f: c_int) -> c_int {
        let n = (n + 4095) & !4095;
        if n == 0 {
            *a = 0;
            return 0;
        }
        let any = f & 1 != 0;
        let over = f & 0x4000 != 0;
        let pointer = sys::mmap(
            if any {
                std::ptr::null_mut()
            } else {
                *a as *mut _
            },
            n,
            sys::PROT_RW,
            sys::MAP_PRIVATE_ANON
                | if any {
                    0
                } else if over {
                    0x10
                } else {
                    sys::MAP_FIXED_NOREPLACE
                },
            -1,
            0,
        );
        if pointer == sys::MAP_FAILED {
            return 3;
        }
        if !any && pointer as usize != *a & !4095 {
            sys::munmap(pointer, n);
            return 3;
        }
        *a = pointer as usize;
        0
    }

    fn vm_deallocate(t: u32, a: usize, n: usize) -> c_int {
        if n > 0 {
            sys::munmap((a & !4095) as *mut _, ((a & 4095) + n + 4095) & !4095);
        }
        0
    }

    fn vm_protect(t: u32, a: usize, n: usize, max: c_int, p: c_int) -> c_int {
        if max != 0 {
            return 0;
        }
        if sys::mprotect(
            (a & !4095) as *mut _,
            ((a & 4095) + n + 4095) & !4095,
            p & 7,
        ) == 0
        {
            0
        } else {
            2
        }
    }

    fn vm_read_overwrite(t: u32, a: usize, n: usize, to: usize, got: *mut usize) -> c_int {
        if t != TASK {
            return 4;
        }
        let (list, r) = ([to, n], [a, n]);
        let k = sys::syscall(
            310,
            sys::getpid() as i64,
            list.as_ptr(),
            1i64,
            r.as_ptr(),
            1i64,
            0i64,
        );
        if k != n as i64 {
            return 1;
        }
        *got = n;
        0
    }

    fn vm_copy(t: u32, a: usize, n: usize, to: usize) -> c_int {
        let mut g = 0;
        vm_read_overwrite(t, a, n, to, &mut g)
    }

    fn mach_vm_read(t: u32, a: usize, n: usize, o: *mut usize, c: *mut u32) -> c_int {
        let mut to = 0;
        let mut g = 0;
        let error = vm_allocate(TASK, &mut to, n, 1);
        if error != 0 {
            return error;
        }
        let e = vm_read_overwrite(t, a, n, to, &mut g);
        if e != 0 {
            vm_deallocate(TASK, to, n);
            return e;
        }
        *o = to;
        *c = n as u32;
        0
    }

    fn mach_vm_region_recurse(
        t: u32,
        a: *mut usize,
        n: *mut usize,
        d: *mut u32,
        o: usize,
        c: *mut u32,
    ) -> c_int {
        if t != TASK {
            return 4;
        }
        let Some((s, e, p, off, shared)) = region(*a) else {
            return 1;
        };
        let mut list = [0u32; 19];
        list[0] = p as u32;
        list[1] = 7;
        list[2] = 1;
        list[3] = off as u32;
        list[4] = (off >> 32) as u32;
        list[6] = ((e - s) / 4096) as u32;
        list[10] = 1;
        list[11] = (if shared { 4u32 } else { 2 }) << 24;
        let k = (*c).min(19);
        std::ptr::copy_nonoverlapping(list.as_ptr(), o as *mut u32, k as usize);
        *c = k;
        *a = s;
        *n = e - s;
        *d = 0;
        0
    }

    fn mach_vm_region(
        t: u32,
        a: *mut usize,
        n: *mut usize,
        k: c_int,
        o: usize,
        c: *mut u32,
        obj: *mut u32,
    ) -> c_int {
        if t != TASK {
            return 4;
        }
        let Some((s, e, p, off, shared)) = region(*a) else {
            return 1;
        };
        if k != 9 || *c < 9 {
            return 4;
        }
        write_at(o, [p, 7, 1, shared as i32, 0]);
        write_at(o + 20, off);
        write_at(o + 28, 0u64);
        *c = 9;
        if !obj.is_null() {
            *obj = 0;
        }
        *a = s;
        *n = e - s;
        0
    }

    fn thread_info(t: u32, k: u32, o: usize, c: *mut u32) -> c_int {
        let Some((u, s, letter, name)) = thread_times(t) else {
            return 4;
        };
        let mut list = [0u32; 28];
        let p = list.as_mut_ptr() as usize;
        let run = match letter {
            'R' => 1,
            'T' => 2,
            _ => 3,
        };
        let number = match k {
            3 => {
                write_at(
                    p,
                    [
                        (u / 1_000_000) as i32,
                        (u % 1_000_000) as i32,
                        (s / 1_000_000) as i32,
                        (s % 1_000_000) as i32,
                        0,
                        1,
                        run,
                        0,
                        0,
                        0,
                    ],
                );
                10
            }
            4 => {
                write_at(p, t as u64);
                write_at(p + 8, system::thread_handle(t));
                6
            }
            5 => {
                write_at(p, [u * 1000, s * 1000]);
                write_at(p + 16, [0i32, 1, run, 0, 0, 31, 31, 63]);
                put_ansi(&name, (p + 48) as *mut u8, 64);
                28
            }
            _ => return 4,
        };
        if *c < number && k != 5 {
            return 4;
        }
        let n = number.min(*c);
        std::ptr::copy_nonoverlapping(list.as_ptr(), o as *mut u32, n as usize);
        *c = n;
        0
    }

    fn thread_get_state(t: u32, k: c_int, o: usize, c: *mut u32) -> c_int {
        let _g = STATE.lock().unwrap();
        if !matches!(k, 4..=8 | 1..=3) {
            return 4;
        }
        if !registers(t) {
            return 5;
        }
        let regs = &raw const REGS as usize;
        let put = |address: usize, k: c_int| match k {
            4 => {
                std::ptr::copy_nonoverlapping(regs as *const u8, address as *mut u8, 168);
                42
            }
            5 => {
                std::ptr::write_bytes(address as *mut u8, 0, 524);
                std::ptr::copy_nonoverlapping(
                    &raw const FLOATS as *const u8,
                    (address + 8) as *mut u8,
                    512,
                );
                131
            }
            _ => {
                std::ptr::write_bytes(address as *mut u8, 0, 16);
                4
            }
        };
        match k {
            4..=6 => {
                let n = [42, 131, 4][k as usize - 4];
                if *c < n {
                    return 4;
                }
                *c = put(o, k);
            }
            7 => {
                if *c < 44 {
                    return 4;
                }
                write_at(o, [4u32, 42]);
                *c = 2 + put(o + 8, 4);
            }
            8 => {
                if *c < 133 {
                    return 4;
                }
                write_at(o, [5u32, 131]);
                *c = 2 + put(o + 8, 5);
            }
            _ => return 4,
        }
        0
    }

    fn thread_set_state(t: u32, k: c_int, o: usize, c: u32) -> c_int {
        no_kernel("thread_set_state")
    }

    fn thread_suspend(t: u32) -> c_int {
        no_kernel("thread_suspend")
    }

    fn thread_resume(t: u32) -> c_int {
        no_kernel("thread_resume")
    }

    fn thread_terminate(t: u32) -> c_int {
        no_kernel("thread_terminate")
    }

    fn thread_policy_set(t: u32, k: u32, v: usize, c: u32) -> c_int {
        0
    }

    fn thread_policy_get(t: u32, k: u32, v: usize, c: *mut u32, d: *mut c_int) -> c_int {
        for i in 0..*c as usize {
            write_at(v + i * 4, 0u32);
        }
        if !d.is_null() {
            *d = 1;
        }
        0
    }

    fn task_threads(t: u32, o: *mut usize, c: *mut u32) -> c_int {
        if t != TASK {
            return 4;
        }
        let list: Vec<u32> = std::fs::read_dir("/proc/self/task")
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|e| e.file_name().to_string_lossy().parse().ok())
            .collect();
        let error = vm_allocate(TASK, o, list.len() * 4, 1);
        if error != 0 {
            return error;
        }
        std::ptr::copy_nonoverlapping(list.as_ptr(), *o as *mut u32, list.len());
        *c = list.len() as u32;
        0
    }

    fn task_suspend(t: u32) -> c_int {
        no_kernel("task_suspend")
    }

    fn task_resume(t: u32) -> c_int {
        no_kernel("task_resume")
    }

    fn task_for_pid(t: u32, p: c_int, o: *mut u32) -> c_int {
        if p == sys::getpid() {
            *o = TASK;
            return 0;
        }
        *o = 0;
        5
    }

    fn pid_for_task(t: u32, o: *mut c_int) -> c_int {
        if t == TASK {
            *o = sys::getpid();
            return 0;
        }
        if let Some(x) = PORTS.lock().unwrap().map().get(&t).filter(|x| x.pid != 0) {
            *o = x.pid as c_int;
            return 0;
        }
        *o = -1;
        5
    }

    fn task_policy_set(t: u32, k: u32, v: usize, c: u32) -> c_int {
        0
    }

    fn task_set_exception_ports(t: u32, m: u32, p: u32, b: c_int, f: c_int) -> c_int {
        0
    }

    fn thread_set_exception_ports(t: u32, m: u32, p: u32, b: c_int, f: c_int) -> c_int {
        0
    }

    fn host_set_exception_ports(t: u32, m: u32, p: u32, b: c_int, f: c_int) -> c_int {
        8
    }

    fn task_get_exception_ports(
        t: u32,
        m: u32,
        ms: usize,
        c: *mut u32,
        p: usize,
        b: usize,
        f: usize,
    ) -> c_int {
        *c = 0;
        0
    }

    fn thread_get_exception_ports(
        t: u32,
        m: u32,
        ms: usize,
        c: *mut u32,
        p: usize,
        b: usize,
        f: usize,
    ) -> c_int {
        *c = 0;
        0
    }

    fn host_get_exception_ports(
        t: u32,
        m: u32,
        ms: usize,
        c: *mut u32,
        p: usize,
        b: usize,
        f: usize,
    ) -> c_int {
        *c = 0;
        8
    }

    fn task_swap_exception_ports(
        t: u32,
        m: u32,
        p: u32,
        b: c_int,
        f: c_int,
        ms: usize,
        c: *mut u32,
    ) -> c_int {
        *c = 0;
        0
    }

    fn thread_swap_exception_ports(
        t: u32,
        m: u32,
        p: u32,
        b: c_int,
        f: c_int,
        ms: usize,
        c: *mut u32,
    ) -> c_int {
        *c = 0;
        0
    }

    fn host_swap_exception_ports(
        t: u32,
        m: u32,
        p: u32,
        b: c_int,
        f: c_int,
        ms: usize,
        c: *mut u32,
    ) -> c_int {
        *c = 0;
        8
    }

    fn __ulock_wait(op: u32, a: usize, v: u64, us: u32) -> c_int {
        ulock(op, a, v, (us != 0).then(|| uptime() + us as u64 * 1000))
    }

    fn __ulock_wait2(op: u32, a: usize, v: u64, ns: u64, v2: u64) -> c_int {
        ulock(op, a, v, (ns != 0).then(|| uptime().saturating_add(ns)))
    }

    fn __ulock_wake(op: u32, a: usize, v: u64) -> c_int {
        let number = if op & 0x100 != 0 { i32::MAX } else { 1 };
        if matches!(op & 0xff, 5 | 6) {
            let w = bucket(a);
            w.fetch_add(1, SeqCst);
            sys::futex_wake(w.as_ptr() as usize, i32::MAX);
            return 0;
        }
        let result = sys::syscall(202, a, if op & 0xff == 3 { 1i64 } else { 129 }, number as i64);
        if result == 0 {
            if op & 0x100_0000 != 0 {
                return -2;
            }
            return fail(2);
        }
        0
    }
}

fn bucket(a: usize) -> &'static AtomicU32 {
    static B: [AtomicU32; 256] = [const { AtomicU32::new(0) }; 256];
    &B[(a >> 3 ^ a >> 11) & 255]
}

unsafe fn ulock(op: u32, address: usize, value: u64, until: Option<u64>) -> c_int {
    let ok = match op & 0xff {
        5 | 6 => {
            let w = bucket(address);
            let s = w.load(SeqCst);
            (*(address as *const std::sync::atomic::AtomicU64)).load(SeqCst) != value
                || sleep_on(w.as_ptr() as usize, s, until)
        }
        3 => {
            let t = until.map(|u| [(u / 1_000_000_000) as i64, (u % 1_000_000_000) as i64]);
            !(sys::syscall(
                202,
                address,
                9i64,
                value as u32 as i64,
                t.as_ref().map_or(std::ptr::null(), |t| t.as_ptr()),
                0usize,
                0xffff_ffffi64,
            ) < 0
                && sys::errno() == 110)
        }
        _ => sleep_on(address, value as u32, until),
    };
    if ok {
        0
    } else if op & 0x100_0000 != 0 {
        -60
    } else {
        fail(60)
    }
}

thread_local! {
    static REPLY: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

fn ids() -> (u32, u32, u32) {
    extern "C" {
        fn getuid() -> u32;
        fn getgid() -> u32;
    }
    unsafe { (sys::getpid() as u32, getuid(), getgid()) }
}

pub fn token() -> [u32; 8] {
    let (p, u, g) = ids();
    [u, u, g, u, g, p, 0, 1]
}

pub fn more(map: &mut HashMap<&'static str, usize>) {
    map.insert("mach_task_self_", cell(TASK as usize));
    map.insert("bootstrap_port", cell(BOOTSTRAP as usize));
    map.insert("NDR_record", cell(1 << 32));
    for (message, name) in [
        ("mach_vm_allocate", "vm_allocate"),
        ("mach_vm_deallocate", "vm_deallocate"),
        ("mach_vm_protect", "vm_protect"),
        ("mach_vm_read_overwrite", "vm_read_overwrite"),
        ("mach_vm_copy", "vm_copy"),
        ("vm_read", "mach_vm_read"),
        ("vm_region_recurse_64", "mach_vm_region_recurse"),
        ("vm_region_64", "mach_vm_region"),
    ] {
        let a = map[name];
        map.insert(message, a);
    }
}
