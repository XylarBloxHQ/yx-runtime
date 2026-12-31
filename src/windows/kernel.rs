use std::collections::BTreeMap;
use std::ffi::c_void;
use std::sync::atomic::Ordering::*;
use std::sync::atomic::{AtomicI64, AtomicU32, AtomicUsize};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use super::{files, pe};
use crate::apis;
use crate::sys::*;
use crate::util::*;
use crate::windows::objects::{self, Kind, Obj};
use crate::windows::thread::{self, last_error, set_error, teb, FLS, SLOTS};

pub static ARGS: OnceLock<Vec<String>> = OnceLock::new();
static CMD: OnceLock<(Vec<u16>, Vec<u8>)> = OnceLock::new();
pub static ENV: Mutex<BTreeMap<String, String>> = Mutex::new(BTreeMap::new());
static REGIONS: Mutex<BTreeMap<usize, usize>> = Mutex::new(BTreeMap::new());
static TLS_USED: Mutex<[bool; 64]> = Mutex::new([false; 64]);
static START: OnceLock<Instant> = OnceLock::new();

fn quote(a: &str) -> String {
    if !a.is_empty() && !a.contains([' ', '\t', '"']) {
        return a.into();
    }
    let (mut out, mut bs) = (String::from("\""), 0);
    for letter in a.chars() {
        if letter == '\\' {
            bs += 1;
        } else {
            if letter == '"' {
                out.push_str(&"\\".repeat(bs + 1));
            }
            bs = 0;
        }
        out.push(letter);
    }
    out + &"\\".repeat(bs) + "\""
}

pub fn init(a: &[String]) {
    START.set(Instant::now()).ok();
    let mut args = a.to_vec();
    args[0] = files::win_path(
        &std::path::Path::new(&a[0])
            .canonicalize()
            .unwrap_or(a[0].clone().into()),
    );
    let c = args.iter().map(|x| quote(x)).collect::<Vec<_>>().join(" ");
    CMD.set((
        wide(&c).into_iter().chain([0]).collect(),
        c.bytes().chain([0]).collect(),
    ))
    .ok();
    ARGS.set(args).ok();
    let mut env = ENV.lock().unwrap();
    env.extend(std::env::vars().filter(|(k, _)| !k.contains('=')));
    for (key, value) in [
        ("PATH", "C:\\windows\\system32;C:\\windows"),
        ("SystemRoot", "C:\\windows"),
        ("windir", "C:\\windows"),
        ("SystemDrive", "C:"),
        ("TEMP", "C:\\users\\player\\Temp"),
        ("TMP", "C:\\users\\player\\Temp"),
        ("USERPROFILE", "C:\\users\\player"),
        ("USERNAME", "player"),
        ("APPDATA", "C:\\users\\player\\AppData\\Roaming"),
        ("LOCALAPPDATA", "C:\\users\\player\\AppData\\Local"),
        ("OS", "Windows_NT"),
        ("PROCESSOR_ARCHITECTURE", "AMD64"),
    ] {
        env.insert(key.into(), value.into());
    }
    for (h, fd) in [(0x10, 0), (0x14, 1), (0x18, 2)] {
        objects::put(
            h,
            Obj::new(Kind::File {
                fd,
                path: format!("/dev/fd/{fd}").into(),
                delete: false,
                dir: Mutex::new(None),
            }),
        );
    }
}

pub fn cmdline() -> (*const u16, *const u8) {
    let c = CMD.get().unwrap();
    (c.0.as_ptr(), c.1.as_ptr())
}

pub fn env(name: &str) -> Option<String> {
    ENV.lock()
        .unwrap()
        .iter()
        .find(|e| e.0.eq_ignore_ascii_case(name))
        .map(|e| e.1.clone())
}

pub unsafe fn map_aligned(size: usize, prot: i32, flags: i32) -> Option<usize> {
    let pointer = mmap(
        std::ptr::null_mut(),
        size + 0x10000,
        prot,
        MAP_PRIVATE_ANON | flags,
        -1,
        0,
    );
    if pointer == MAP_FAILED {
        return None;
    }
    let (p, a) = (pointer as usize, (pointer as usize + 0xffff) & !0xffff);
    if a > p {
        munmap(p as *mut c_void, a - p);
    }
    let end = p + size + 0x10000;
    let e = (a + size + 0xfff) & !0xfff;
    if end > e {
        munmap(e as *mut c_void, end - e);
    }
    Some(a)
}

fn prot(p: u32) -> i32 {
    match p & 0xff {
        1 => 0,
        2 => 1,
        4 | 8 => 3,
        0x10 | 0x20 => 5,
        _ => 7,
    }
}

fn region(a: usize) -> (usize, usize, u32) {
    let message = std::fs::read_to_string("/proc/self/maps").unwrap_or_default();
    let mut last = 0;
    for line in message.lines() {
        let (r, rest) = line.split_once(' ').unwrap();
        let (text, e) = r.split_once('-').unwrap();
        let (s, e) = (
            usize::from_str_radix(text, 16).unwrap(),
            usize::from_str_radix(e, 16).unwrap_or(usize::MAX),
        );
        if a < s {
            return (last, s, 0);
        }
        if a < e {
            let bytes = rest.as_bytes();
            return (
                s,
                e,
                match (bytes[0] == b'r', bytes[1] == b'w', bytes[2] == b'x') {
                    (_, true, false) => 4,
                    (_, true, true) => 0x40,
                    (_, false, true) => 0x20,
                    (true, ..) => 2,
                    _ => 1,
                },
            );
        }
        last = e;
    }
    (last, 0x7fff_ffff_0000, 0)
}

fn now() -> i64 {
    let t = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    files::filetime(t.as_secs() as i64, t.subsec_nanos() as i64)
}

fn wait_code(r: Option<usize>) -> u32 {
    r.map_or(258, |i| i as u32)
}

unsafe fn cs_lock(c: usize, tryit: bool) -> bool {
    let (me, s) = (gettid() as usize, &*((c + 24) as *const AtomicU32));
    let owner = &*((c + 16) as *const AtomicUsize);
    if owner.load(Relaxed) == me {
        write_at(c + 12, read_at::<i32>(c + 12) + 1);
        return true;
    }
    if s.compare_exchange(0, 1, Acquire, Relaxed).is_err() {
        if tryit {
            return false;
        }
        for _ in 0..100 {
            std::hint::spin_loop();
        }
        while s.swap(2, Acquire) != 0 {
            futex_wait(c + 24, 2, u32::MAX);
        }
    }
    owner.store(me, Relaxed);
    write_at(c + 12, 1i32);
    true
}

unsafe fn cs_unlock(c: usize) {
    let number = read_at::<i32>(c + 12) - 1;
    write_at(c + 12, number);
    if number > 0 {
        return;
    }
    (*((c + 16) as *const AtomicUsize)).store(0, Relaxed);
    if (*((c + 24) as *const AtomicU32)).swap(0, Release) == 2 {
        futex_wake(c + 24, 1);
    }
}

pub unsafe fn lock(c: usize) {
    cs_lock(c, false);
}

pub unsafe fn unlock(c: usize) {
    cs_unlock(c)
}

unsafe fn srw(l: usize, write: bool, tryit: bool) -> bool {
    let (s, w) = (&*(l as *const AtomicU32), &*((l + 4) as *const AtomicU32));
    loop {
        let value = s.load(SeqCst);
        let free = if write { value == 0 } else { value >> 31 == 0 };
        if free {
            if s.compare_exchange(
                value,
                if write { 1 << 31 } else { value + 1 },
                SeqCst,
                SeqCst,
            )
            .is_ok()
            {
                return true;
            }
            continue;
        }
        if tryit {
            return false;
        }
        w.fetch_add(1, SeqCst);
        futex_wait(l, value, u32::MAX);
        w.fetch_sub(1, SeqCst);
    }
}

unsafe fn srw_free(l: usize, write: bool) {
    let s = &*(l as *const AtomicU32);
    if write {
        s.store(0, SeqCst);
    } else {
        s.fetch_sub(1, SeqCst);
    }
    if (*((l + 4) as *const AtomicU32)).load(SeqCst) > 0 {
        futex_wake(l, i32::MAX);
    }
}

unsafe fn cv_wake(c: usize, n: i32) {
    (*(c as *const AtomicU32)).fetch_add(1, SeqCst);
    futex_wake(c, n);
}

unsafe fn module_handle(name: Option<String>) -> usize {
    match name {
        None => pe::main_module().base,
        Some(n) => pe::loaded(&n)
            .map(|m| m.base)
            .or(pe::builtin(&n))
            .unwrap_or_else(|| {
                set_error(126);
                0
            }),
    }
}

unsafe fn load_library(name: String) -> usize {
    if let Some(b) = pe::builtin(&name) {
        return b;
    }
    if let Some(m) = pe::loaded(&name) {
        return m.base;
    }
    let had = pe::modules().len();
    let dir = pe::main_module().path.parent().unwrap().to_path_buf();
    match pe::load_dll(&name, &dir) {
        Ok(dll) => {
            let new = pe::modules().split_off(had);
            for x in &new {
                thread::add_tls(x);
            }
            for x in new.iter().rev() {
                thread::notify(x, 1);
            }
            dll.base
        }
        Err(_) => {
            set_error(126);
            0
        }
    }
}

unsafe fn sync(make: Kind, set: bool, name: String) -> usize {
    let (object, old) = objects::named(&name, || {
        let o = Obj::new(make);
        o.set.store(set, SeqCst);
        o
    });
    set_error(if old { 183 } else { 0 });
    objects::add(object)
}

unsafe fn mod_entry(h: usize, o: usize) -> i32 {
    let Some(object) = objects::get(h) else {
        set_error(6);
        return 0;
    };
    let Kind::Snapshot { next } = &object.kind else {
        set_error(6);
        return 0;
    };
    let ms = pe::modules();
    let Some(module) = ms.get(next.fetch_add(1, SeqCst)) else {
        set_error(18);
        return 0;
    };
    write_at(o + 8, getpid());
    write_at(o + 24, module.base);
    write_at(o + 32, module.size as u32);
    write_at(o + 40, module.base);
    put_wide(&module.name, (o + 48) as *mut u16, 256);
    put_wide(&files::win_path(&module.path), (o + 560) as *mut u16, 260);
    1
}

apis! {
    fn GetLastError() -> u32 {
        last_error()
    }

    fn SetLastError(e: u32) {
        set_error(e)
    }

    fn GetCurrentProcess() -> usize {
        !0
    }

    fn GetCurrentThread() -> usize {
        !1
    }

    fn GetCurrentProcessId() -> u32 {
        getpid() as u32
    }

    fn GetCurrentThreadId() -> u32 {
        gettid()
    }

    fn ExitProcess(c: u32) {
        crate::windows::crt::exit_process(c)
    }

    fn TerminateProcess(h: usize, c: u32) -> i32 {
        crate::windows::crt::flush_all();
        _exit(c as i32)
    }

    fn GetCommandLineW() -> *const u16 {
        cmdline().0
    }

    fn GetCommandLineA() -> *const u8 {
        cmdline().1
    }

    fn GetStartupInfoW(o: usize) {
        std::ptr::write_bytes(o as *mut u8, 0, 104);
        write_at(o, 104u32);
    }

    fn GetStartupInfoA(o: usize) {
        GetStartupInfoW(o)
    }

    fn IsDebuggerPresent() -> i32 {
        0
    }

    fn OutputDebugStringA(s: *const u8) {}

    fn OutputDebugStringW(s: *const u16) {}

    fn IsProcessorFeaturePresent(f: u32) -> i32 {
        matches!(
            f,
            2 | 3 | 6 | 8 | 10 | 12 | 13 | 14 | 17 | 23 | 36 | 37 | 38
        ) as i32
    }

    fn GetSystemInfo(o: usize) {
        std::ptr::write_bytes(o as *mut u8, 0, 48);
        let n = std::thread::available_parallelism().map_or(1, |n| n.get());
        write_at(o, 9u16);
        write_at(o + 4, 0x1000u32);
        write_at(o + 8, 0x10000usize);
        write_at(o + 16, 0x7fff_fffe_ffffusize);
        write_at(o + 24, (1usize << n.min(63)) - 1);
        write_at(o + 32, n as u32);
        write_at(o + 36, 8664u32);
        write_at(o + 40, 0x10000u32);
    }

    fn GetNativeSystemInfo(o: usize) {
        GetSystemInfo(o)
    }

    fn EncodePointer(p: usize) -> usize {
        p
    }

    fn DecodePointer(p: usize) -> usize {
        p
    }

    fn VirtualAlloc(a: usize, n: usize, t: u32, p: u32) -> usize {
        if t & 0x3000 == 0 || n == 0 {
            set_error(87);
            return 0;
        }
        let pr = if t & 0x1000 != 0 { prot(p) } else { PROT_NONE };
        if t & 0x2000 != 0 || a == 0 {
            let r = if a == 0 {
                map_aligned(n, pr, MAP_NORESERVE)
            } else {
                let pointer = a & !0xffff;
                let l = (a + n - pointer + 0xfff) & !0xfff;
                let m = mmap(
                    pointer as *mut c_void,
                    l,
                    pr,
                    MAP_PRIVATE_ANON | MAP_NORESERVE | MAP_FIXED_NOREPLACE,
                    -1,
                    0,
                ) as usize;
                if m == pointer {
                    Some(pointer)
                } else {
                    if m != !0 {
                        munmap(m as *mut c_void, l);
                    }
                    None
                }
            };
            let Some(r) = r else {
                set_error(if a == 0 { 8 } else { 487 });
                return 0;
            };
            REGIONS
                .lock()
                .unwrap()
                .insert(r, (a.max(r) - r + n + 0xfff) & !0xfff);
            return r;
        }
        let pointer = a & !0xfff;
        if mprotect(pointer as *mut c_void, (a + n - pointer + 0xfff) & !0xfff, pr) != 0 {
            set_error(487);
            return 0;
        }
        pointer
    }

    fn VirtualFree(a: usize, n: usize, t: u32) -> i32 {
        if t & 0x8000 != 0 {
            return match REGIONS.lock().unwrap().remove(&a) {
                Some(regions) => {
                    munmap(a as *mut c_void, regions);
                    1
                }
                None => {
                    set_error(487);
                    0
                }
            };
        }
        let l = if n == 0 {
            REGIONS.lock().unwrap().get(&a).copied().unwrap_or(0)
        } else {
            n
        };
        let pointer = a & !0xfff;
        (mmap(
            pointer as *mut c_void,
            (a + l - pointer + 0xfff) & !0xfff,
            PROT_NONE,
            MAP_PRIVATE_ANON | MAP_NORESERVE | 0x10,
            -1,
            0,
        ) != MAP_FAILED) as i32
    }

    fn VirtualProtect(a: usize, n: usize, p: u32, old: *mut u32) -> i32 {
        let was = region(a).2;
        if was == 0 {
            set_error(487);
            return 0;
        }
        if !old.is_null() {
            *old = was;
        }
        let pointer = a & !0xfff;
        if mprotect(pointer as *mut c_void, (a + n - pointer + 0xfff) & !0xfff, prot(p)) != 0 {
            set_error(487);
            return 0;
        }
        1
    }

    fn VirtualQuery(a: usize, o: usize, n: usize) -> usize {
        let (_, e, p) = region(a);
        let b = a & !0xfff;
        std::ptr::write_bytes(o as *mut u8, 0, 48);
        write_at(o, b);
        write_at(o + 24, e - b);
        if p == 0 {
            write_at(o + 32, 0x10000u32);
            write_at(o + 36, 1u32);
            return 48;
        }
        let module = pe::module_at(a);
        let r = REGIONS
            .lock()
            .unwrap()
            .range(..=a)
            .next_back()
            .filter(|r| a < r.0 + r.1)
            .map(|r| *r.0);
        write_at(o + 8, module.map(|m| m.base).or(r).unwrap_or(b));
        write_at(o + 16, p);
        write_at(o + 32, if p == 1 { 0x2000u32 } else { 0x1000 });
        write_at(o + 36, if p == 1 { 0u32 } else { p });
        write_at(o + 40, if module.is_some() { 0x100_0000u32 } else { 0x2_0000 });
        48
    }

    fn FlushInstructionCache(h: usize, a: usize, n: usize) -> i32 {
        1
    }

    fn GetProcessHeap() -> usize {
        0x10000
    }

    fn HeapCreate(f: u32, a: usize, b: usize) -> usize {
        0x10000
    }

    fn HeapDestroy(h: usize) -> i32 {
        1
    }

    fn HeapSetInformation(h: usize, c: u32, p: usize, n: usize) -> i32 {
        1
    }

    fn HeapAlloc(h: usize, f: u32, n: usize) -> *mut c_void {
        if f & 8 != 0 {
            calloc(1, n.max(1))
        } else {
            malloc(n.max(1))
        }
    }

    fn HeapReAlloc(h: usize, f: u32, p: *mut c_void, n: usize) -> *mut c_void {
        let old = malloc_usable_size(p);
        let pointer = realloc(p, n.max(1));
        if f & 8 != 0 && !pointer.is_null() && n > old {
            std::ptr::write_bytes((pointer as *mut u8).add(old), 0, n - old);
        }
        pointer
    }

    fn HeapFree(h: usize, f: u32, p: *mut c_void) -> i32 {
        free(p);
        1
    }

    fn HeapSize(h: usize, f: u32, p: *mut c_void) -> usize {
        malloc_usable_size(p)
    }

    fn LocalAlloc(f: u32, n: usize) -> *mut c_void {
        HeapAlloc(0, if f & 0x40 != 0 { 8 } else { 0 }, n)
    }

    fn LocalFree(p: *mut c_void) -> usize {
        free(p);
        0
    }

    fn GlobalAlloc(f: u32, n: usize) -> *mut c_void {
        LocalAlloc(f, n)
    }

    fn GlobalFree(p: *mut c_void) -> usize {
        free(p);
        0
    }

    fn GlobalLock(p: usize) -> usize {
        p
    }

    fn GlobalUnlock(p: usize) -> i32 {
        1
    }

    fn GlobalSize(p: *mut c_void) -> usize {
        malloc_usable_size(p)
    }

    fn SetThreadExecutionState(f: u32) -> u32 {
        0x8000_0000
    }

    fn VerSetConditionMask(m: u64, t: u32, c: u8) -> u64 {
        m | (c as u64 & 7) << (t.trailing_zeros() * 3)
    }

    fn VerifyVersionInfoW(v: usize, t: u32, m: u64) -> i32 {
        1
    }

    fn RtlVerifyVersionInfo(v: usize, t: u32, m: u64) -> u32 {
        0
    }

    fn RtlGetVersion(v: usize) -> u32 {
        write_at(v + 4, 10u32);
        write_at(v + 8, 0u32);
        write_at(v + 12, 22631u32);
        write_at(v + 16, 2u32);
        0
    }

    fn GlobalMemoryStatusEx(o: usize) -> i32 {
        let message = std::fs::read_to_string("/proc/meminfo").unwrap_or_default();
        let g = |key: &str| {
            message.lines()
                .find(|l| l.starts_with(key))
                .and_then(|l| l.split_whitespace().nth(1)?.parse::<u64>().ok())
                .unwrap_or(0)
                * 1024
        };
        let (t, a) = (g("MemTotal"), g("MemAvailable"));
        write_at(o + 4, ((t - a) * 100 / t.max(1)) as u32);
        for (i, value) in [t, a, t, a, 0x7fff_fffe_0000, 0x7000_0000_0000, 0]
            .iter()
            .enumerate()
        {
            write_at(o + 8 + i * 8, *value);
        }
        1
    }

    fn CreateFileMappingW(f: usize, sa: usize, p: u32, hi: u32, lo: u32, n: *const u16) -> usize {
        let mut size = (hi as u64) << 32 | lo as u64;
        let fd = if f == !0 {
            let fd = memfd_create(c"fallen".as_ptr(), 1);
            ftruncate(fd, size as i64);
            fd
        } else {
            let Some((fd, _k)) = files::fd_of(f) else {
                set_error(6);
                return 0;
            };
            let len = lseek(fd, 0, 2) as u64;
            if size == 0 {
                size = len;
            }
            if size == 0 {
                set_error(1006);
                return 0;
            }
            if size > len {
                ftruncate(fd, size as i64);
            }
            dup(fd)
        };
        sync(Kind::Mapping { fd, size }, false, wstr(n))
    }

    fn CreateFileMappingA(f: usize, sa: usize, p: u32, hi: u32, lo: u32, n: *const u8) -> usize {
        let mut w = wide(&astr(n));
        w.push(0);
        CreateFileMappingW(f, sa, p, hi, lo, w.as_ptr())
    }

    fn MapViewOfFile(h: usize, access: u32, hi: u32, lo: u32, n: usize) -> usize {
        let Some(object) = objects::get(h) else {
            set_error(6);
            return 0;
        };
        let Kind::Mapping { fd, size } = &object.kind else {
            set_error(6);
            return 0;
        };
        let off = (hi as u64) << 32 | lo as u64;
        let n = if n == 0 {
            size.saturating_sub(off) as usize
        } else {
            n
        };
        let pointer = mmap(
            std::ptr::null_mut(),
            n,
            if access & 3 != 0 { 3 } else { 1 },
            if access & 0xf == 1 { 2 } else { 1 },
            *fd,
            off as i64,
        );
        if pointer == MAP_FAILED {
            set_error(files::win_error(errno()));
            return 0;
        }
        REGIONS.lock().unwrap().insert(pointer as usize, n);
        pointer as usize
    }

    fn UnmapViewOfFile(p: usize) -> i32 {
        VirtualFree(p, 0, 0x8000)
    }

    fn QueryPerformanceFrequency(o: *mut i64) -> i32 {
        *o = 10_000_000;
        1
    }

    fn QueryPerformanceCounter(o: *mut i64) -> i32 {
        *o = (START.get().unwrap().elapsed().as_nanos() / 100) as i64 + 10_000_000;
        1
    }

    fn GetTickCount64() -> u64 {
        START.get().unwrap().elapsed().as_millis() as u64 + 1000
    }

    fn GetTickCount() -> u32 {
        GetTickCount64() as u32
    }

    fn timeGetTime() -> u32 {
        GetTickCount64() as u32
    }

    fn timeBeginPeriod(n: u32) -> u32 {
        0
    }

    fn timeEndPeriod(n: u32) -> u32 {
        0
    }

    fn GetSystemTimeAsFileTime(o: *mut i64) {
        o.write_unaligned(now())
    }

    fn GetSystemTimePreciseAsFileTime(o: *mut i64) {
        o.write_unaligned(now())
    }

    fn Sleep(ms: u32) {
        if ms == 0 {
            std::thread::yield_now()
        } else if ms == u32::MAX {
            loop {
                std::thread::park()
            }
        } else {
            std::thread::sleep(Duration::from_millis(ms as u64))
        }
    }

    fn SleepEx(ms: u32, a: i32) -> u32 {
        Sleep(ms);
        0
    }

    fn SwitchToThread() -> i32 {
        std::thread::yield_now();
        1
    }

    fn CreateThread(
        sa: usize,
        stack: usize,
        f: usize,
        arg: usize,
        flags: u32,
        id: *mut u32,
    ) -> usize {
        let object = thread::spawn(f, arg, stack, flags & 4 != 0);
        if let (Kind::Thread { tid, .. }, false) = (&object.kind, id.is_null()) {
            *id = *tid;
        }
        objects::add(object)
    }

    fn ExitThread(c: u32) {
        thread::end(c)
    }

    fn ResumeThread(h: usize) -> u32 {
        let Some(object) = objects::get(h) else {
            set_error(6);
            return !0;
        };
        let gate = object.gate.lock().unwrap().clone();
        gate.map_or(0, |g| {
            let mut n = g.0.lock().unwrap();
            let was = *n;
            if was > 0 {
                *n -= 1;
                g.1.notify_all();
            }
            was as u32
        })
    }

    fn GetExitCodeThread(h: usize, c: *mut u32) -> i32 {
        let Some(object) = objects::get(h) else {
            set_error(6);
            return 0;
        };
        if let Kind::Thread { exit, .. } = &object.kind {
            *c = exit.load(SeqCst) as u32;
            1
        } else {
            set_error(6);
            0
        }
    }

    fn GetThreadId(h: usize) -> u32 {
        objects::get(h).map_or(0, |object| {
            if let Kind::Thread { tid, .. } = &object.kind {
                *tid
            } else {
                0
            }
        })
    }

    fn SetThreadPriority(h: usize, p: i32) -> i32 {
        1
    }

    fn GetThreadPriority(h: usize) -> i32 {
        0
    }

    fn SetThreadDescription(h: usize, n: *const u16) -> i32 {
        0
    }

    fn SetThreadStackGuarantee(n: *mut u32) -> i32 {
        1
    }

    fn SetThreadAffinityMask(h: usize, m: usize) -> usize {
        m
    }

    fn SetPriorityClass(h: usize, p: u32) -> i32 {
        1
    }

    fn IsThreadAFiber() -> i32 {
        0
    }

    fn TlsAlloc() -> u32 {
        let mut tls_used = TLS_USED.lock().unwrap();
        match tls_used.iter().position(|x| !x) {
            Some(i) => {
                tls_used[i] = true;
                write_at(teb() + SLOTS + i * 8, 0usize);
                i as u32
            }
            None => {
                set_error(8);
                !0
            }
        }
    }

    fn TlsFree(i: u32) -> i32 {
        TLS_USED.lock().unwrap()[i as usize & 63] = false;
        1
    }

    fn TlsGetValue(i: u32) -> usize {
        set_error(0);
        if i < 64 {
            read_at(teb() + SLOTS + i as usize * 8)
        } else {
            set_error(87);
            0
        }
    }

    fn TlsSetValue(i: u32, v: usize) -> i32 {
        if i < 64 {
            write_at(teb() + SLOTS + i as usize * 8, v);
            1
        } else {
            set_error(87);
            0
        }
    }

    fn FlsAlloc(cb: usize) -> u32 {
        let mut callbacks = thread::FLS_CALLBACKS.lock().unwrap();
        let i = callbacks.iter().position(|x| x.is_none()).unwrap_or(callbacks.len());
        if i >= 512 {
            set_error(8);
            return !0;
        }
        if i == callbacks.len() {
            callbacks.push(None);
        }
        callbacks[i] = Some(cb);
        i as u32
    }

    fn FlsFree(i: u32) -> i32 {
        if let Some(x) = thread::FLS_CALLBACKS.lock().unwrap().get_mut(i as usize) {
            *x = None;
        }
        1
    }

    fn FlsGetValue(i: u32) -> usize {
        set_error(0);
        if i < 512 {
            read_at(teb() + FLS + i as usize * 8)
        } else {
            set_error(87);
            0
        }
    }

    fn FlsSetValue(i: u32, v: usize) -> i32 {
        if i < 512 {
            write_at(teb() + FLS + i as usize * 8, v);
            1
        } else {
            set_error(87);
            0
        }
    }

    fn CloseHandle(h: usize) -> i32 {
        if h >= !1 || objects::close(h) {
            1
        } else {
            set_error(6);
            0
        }
    }

    fn DuplicateHandle(
        a: usize,
        h: usize,
        b: usize,
        out: *mut usize,
        access: u32,
        inherit: i32,
        opt: u32,
    ) -> i32 {
        if h == !0 {
            *out = h;
            return 1;
        }
        match objects::get(h) {
            Some(object) => {
                *out = objects::add(object);
                if opt & 1 != 0 {
                    objects::close(h);
                }
                1
            }
            None => {
                set_error(6);
                0
            }
        }
    }

    fn SetHandleInformation(h: usize, m: u32, f: u32) -> i32 {
        1
    }

    fn WaitForSingleObject(h: usize, ms: u32) -> u32 {
        match objects::get(h) {
            Some(o) => wait_code(objects::wait(&[o], false, ms)),
            None => {
                set_error(6);
                !0
            }
        }
    }

    fn WaitForSingleObjectEx(h: usize, ms: u32, a: i32) -> u32 {
        WaitForSingleObject(h, ms)
    }

    fn WaitForMultipleObjects(n: u32, h: *const usize, all: i32, ms: u32) -> u32 {
        let objects: Vec<_> = (0..n as usize)
            .filter_map(|i| objects::get(*h.add(i)))
            .collect();
        if objects.len() != n as usize || n == 0 {
            set_error(6);
            return !0;
        }
        wait_code(objects::wait(&objects, all != 0, ms))
    }

    fn CreateEventW(sa: usize, manual: i32, set: i32, n: *const u16) -> usize {
        sync(
            Kind::Event {
                manual: manual != 0,
            },
            set != 0,
            wstr(n),
        )
    }

    fn CreateEventA(sa: usize, manual: i32, set: i32, n: *const u8) -> usize {
        sync(
            Kind::Event {
                manual: manual != 0,
            },
            set != 0,
            astr(n),
        )
    }

    fn CreateEventExW(sa: usize, n: *const u16, f: u32, a: u32) -> usize {
        sync(Kind::Event { manual: f & 1 != 0 }, f & 2 != 0, wstr(n))
    }

    fn SetEvent(h: usize) -> i32 {
        match objects::get(h) {
            Some(object) => {
                object.signal();
                1
            }
            None => {
                set_error(6);
                0
            }
        }
    }

    fn ResetEvent(h: usize) -> i32 {
        match objects::get(h) {
            Some(object) => {
                object.set.store(false, SeqCst);
                1
            }
            None => {
                set_error(6);
                0
            }
        }
    }

    fn CreateMutexW(sa: usize, own: i32, n: *const u16) -> usize {
        let h = sync(
            Kind::Mutex {
                owner: AtomicUsize::new(0),
                depth: AtomicI64::new(0),
            },
            false,
            wstr(n),
        );
        if own != 0 && last_error() == 0 {
            WaitForSingleObject(h, 0);
            set_error(0);
        }
        h
    }

    fn CreateMutexA(sa: usize, own: i32, n: *const u8) -> usize {
        let mut w = wide(&astr(n));
        w.push(0);
        CreateMutexW(sa, own, w.as_ptr())
    }

    fn ReleaseMutex(h: usize) -> i32 {
        let Some(object) = objects::get(h) else {
            set_error(6);
            return 0;
        };
        let Kind::Mutex { owner, depth } = &object.kind else {
            set_error(6);
            return 0;
        };
        if owner.load(SeqCst) != gettid() as usize {
            set_error(288);
            return 0;
        }
        objects::update(|| {
            if depth.fetch_sub(1, SeqCst) == 1 {
                owner.store(0, SeqCst)
            }
        });
        1
    }

    fn CreateSemaphoreW(sa: usize, n: i32, max: i32, name: *const u16) -> usize {
        sync(
            Kind::Semaphore {
                count: AtomicI64::new(n as i64),
                max: max as i64,
            },
            false,
            wstr(name),
        )
    }

    fn CreateSemaphoreA(sa: usize, n: i32, max: i32, name: *const u8) -> usize {
        sync(
            Kind::Semaphore {
                count: AtomicI64::new(n as i64),
                max: max as i64,
            },
            false,
            astr(name),
        )
    }

    fn ReleaseSemaphore(h: usize, n: i32, old: *mut i32) -> i32 {
        let Some(object) = objects::get(h) else {
            set_error(6);
            return 0;
        };
        let Kind::Semaphore { count, max } = &object.kind else {
            set_error(6);
            return 0;
        };
        objects::update(|| {
            let c = count.load(SeqCst);
            if c + n as i64 > *max {
                set_error(298);
                return 0;
            }
            if !old.is_null() {
                *old = c as i32;
            }
            count.fetch_add(n as i64, SeqCst);
            1
        })
    }

    fn CreateWaitableTimerExW(sa: usize, n: *const u16, f: u32, a: u32) -> usize {
        sync(
            Kind::Timer {
                manual: f & 1 != 0,
                due: Mutex::new(None),
            },
            false,
            wstr(n),
        )
    }

    fn CreateWaitableTimerW(sa: usize, manual: i32, n: *const u16) -> usize {
        CreateWaitableTimerExW(sa, n, manual as u32 & 1, 0)
    }

    fn SetWaitableTimer(
        h: usize,
        at: *const i64,
        period: i32,
        cb: usize,
        arg: usize,
        r: i32,
    ) -> i32 {
        let Some(object) = objects::get(h) else {
            set_error(6);
            return 0;
        };
        let Kind::Timer { due, .. } = &object.kind else {
            set_error(6);
            return 0;
        };
        let d = if *at < 0 { -*at } else { (*at - now()).max(0) } as u64;
        objects::update(|| {
            object.set.store(false, SeqCst);
            *due.lock().unwrap() = Some((
                Instant::now() + Duration::from_nanos(d * 100),
                Duration::from_millis(period as u64),
            ));
        });
        1
    }

    fn CancelWaitableTimer(h: usize) -> i32 {
        let Some(object) = objects::get(h) else {
            set_error(6);
            return 0;
        };
        if let Kind::Timer { due, .. } = &object.kind {
            *due.lock().unwrap() = None;
        }
        1
    }

    fn InitializeCriticalSection(c: usize) {
        std::ptr::write_bytes(c as *mut u8, 0, 40);
    }

    fn InitializeCriticalSectionAndSpinCount(c: usize, n: u32) -> i32 {
        InitializeCriticalSection(c);
        1
    }

    fn InitializeCriticalSectionEx(c: usize, n: u32, f: u32) -> i32 {
        InitializeCriticalSection(c);
        1
    }

    fn DeleteCriticalSection(c: usize) {}

    fn EnterCriticalSection(c: usize) {
        cs_lock(c, false);
    }

    fn TryEnterCriticalSection(c: usize) -> i32 {
        cs_lock(c, true) as i32
    }

    fn LeaveCriticalSection(c: usize) {
        cs_unlock(c)
    }

    fn InitializeSRWLock(l: usize) {
        write_at(l, 0usize)
    }

    fn AcquireSRWLockExclusive(l: usize) {
        srw(l, true, false);
    }

    fn AcquireSRWLockShared(l: usize) {
        srw(l, false, false);
    }

    fn TryAcquireSRWLockExclusive(l: usize) -> u8 {
        srw(l, true, true) as u8
    }

    fn TryAcquireSRWLockShared(l: usize) -> u8 {
        srw(l, false, true) as u8
    }

    fn ReleaseSRWLockExclusive(l: usize) {
        srw_free(l, true)
    }

    fn ReleaseSRWLockShared(l: usize) {
        srw_free(l, false)
    }

    fn InitializeConditionVariable(c: usize) {
        write_at(c, 0usize)
    }

    fn WakeConditionVariable(c: usize) {
        cv_wake(c, 1)
    }

    fn WakeAllConditionVariable(c: usize) {
        cv_wake(c, i32::MAX)
    }

    fn SleepConditionVariableCS(c: usize, l: usize, ms: u32) -> i32 {
        let value = (*(c as *const AtomicU32)).load(SeqCst);
        cs_unlock(l);
        let ok = futex_wait(c, value, ms);
        cs_lock(l, false);
        if !ok {
            set_error(1460);
        }
        ok as i32
    }

    fn SleepConditionVariableSRW(c: usize, l: usize, ms: u32, f: u32) -> i32 {
        let value = (*(c as *const AtomicU32)).load(SeqCst);
        srw_free(l, f & 1 == 0);
        let ok = futex_wait(c, value, ms);
        srw(l, f & 1 == 0, false);
        if !ok {
            set_error(1460);
        }
        ok as i32
    }

    fn WaitOnAddress(a: usize, cmp: usize, n: usize, ms: u32) -> i32 {
        let w = a & !3;
        let value = (*(w as *const AtomicU32)).load(SeqCst);
        let same = match n {
            1 | 2 => {
                (value >> ((a & 3) * 8)) & (if n == 1 { 0xff } else { 0xffff })
                    == if n == 1 {
                        read_at::<u8>(cmp) as u32
                    } else {
                        read_at::<u16>(cmp) as u32
                    }
            }
            4 => value == read_at::<u32>(cmp),
            _ => read_at::<u64>(a) == read_at::<u64>(cmp),
        };
        if !same {
            return 1;
        }
        let ms2 = if n == 8 { ms.min(1) } else { ms };
        if !futex_wait(w, value, ms2) && ms2 == ms {
            set_error(1460);
            return 0;
        }
        1
    }

    fn WakeByAddressSingle(a: usize) {
        futex_wake(a & !3, i32::MAX)
    }

    fn WakeByAddressAll(a: usize) {
        futex_wake(a & !3, i32::MAX)
    }

    fn InitOnceExecuteOnce(o: usize, f: usize, arg: usize, ctx: *mut usize) -> i32 {
        static L: Mutex<()> = Mutex::new(());
        if read_at::<usize>(o) & 2 != 0 {
            if !ctx.is_null() {
                *ctx = read_at::<usize>(o) & !3;
            }
            return 1;
        }
        let _g = L.lock().unwrap();
        if read_at::<usize>(o) & 2 != 0 {
            return 1;
        }
        let mut c = 0usize;
        let result = std::mem::transmute::<usize, extern "win64" fn(usize, usize, *mut usize) -> i32>(f)(
            o, arg, &mut c,
        );
        if result != 0 {
            write_at(o, c | 2);
            if !ctx.is_null() {
                *ctx = c;
            }
        }
        result
    }

    fn InitializeSListHead(h: usize) {
        write_at(h, 0u128)
    }

    fn GetModuleHandleW(n: *const u16) -> usize {
        module_handle((!n.is_null()).then(|| wstr(n)))
    }

    fn GetModuleHandleA(n: *const u8) -> usize {
        module_handle((!n.is_null()).then(|| astr(n)))
    }

    fn GetModuleHandleExW(f: u32, n: *const u16, out: *mut usize) -> i32 {
        *out = if f & 4 != 0 {
            pe::module_at(n as usize).map_or(0, |m| m.base)
        } else {
            GetModuleHandleW(n)
        };
        if *out == 0 {
            set_error(126);
        }
        (*out != 0) as i32
    }

    fn GetModuleFileNameW(h: usize, b: *mut u16, n: u32) -> u32 {
        let path = if h == 0 {
            pe::main_module().path.clone()
        } else {
            match pe::module_at(h) {
                Some(m) => m.path.clone(),
                None => {
                    set_error(126);
                    return 0;
                }
            }
        };
        let r = put_wide(&files::win_path(&path), b, n);
        if r > n {
            set_error(122);
            return n;
        }
        r
    }

    fn GetModuleFileNameA(h: usize, b: *mut u8, n: u32) -> u32 {
        let mut w = [0u16; 1024];
        if GetModuleFileNameW(h, w.as_mut_ptr(), 1024) == 0 {
            return 0;
        }
        let r = put_ansi(&wstr(w.as_ptr()), b, n);
        if r > n {
            set_error(122);
            return n;
        }
        r
    }

    fn LoadLibraryW(n: *const u16) -> usize {
        load_library(wstr(n))
    }

    fn LoadLibraryA(n: *const u8) -> usize {
        load_library(astr(n))
    }

    fn LoadLibraryExW(n: *const u16, h: usize, f: u32) -> usize {
        load_library(wstr(n))
    }

    fn LoadLibraryExA(n: *const u8, h: usize, f: u32) -> usize {
        load_library(astr(n))
    }

    fn FreeLibrary(h: usize) -> i32 {
        1
    }

    fn DisableThreadLibraryCalls(h: usize) -> i32 {
        1
    }

    fn GetProcAddress(h: usize, n: *const u8) -> usize {
        let (name, ord) = if (n as usize) < 0x10000 {
            (String::new(), n as u32)
        } else {
            (astr(n), 0)
        };
        let r = match pe::module_at(h) {
            Some(m) => pe::find(m, &name, ord),
            None => pe::api(&name),
        };
        r.unwrap_or_else(|| {
            set_error(127);
            0
        })
    }

    fn CreateToolhelp32Snapshot(f: u32, pid: u32) -> usize {
        objects::add(Obj::new(Kind::Snapshot {
            next: AtomicUsize::new(0),
        }))
    }

    fn Module32FirstW(h: usize, o: usize) -> i32 {
        mod_entry(h, o)
    }

    fn Module32NextW(h: usize, o: usize) -> i32 {
        mod_entry(h, o)
    }

    fn GetEnvironmentVariableW(n: *const u16, b: *mut u16, c: u32) -> u32 {
        match env(&wstr(n)) {
            Some(env) => {
                set_error(0);
                put_wide(&env, b, c)
            }
            None => {
                set_error(203);
                0
            }
        }
    }

    fn GetEnvironmentVariableA(n: *const u8, b: *mut u8, c: u32) -> u32 {
        match env(&astr(n)) {
            Some(env) => {
                set_error(0);
                put_ansi(&env, b, c)
            }
            None => {
                set_error(203);
                0
            }
        }
    }

    fn SetEnvironmentVariableW(n: *const u16, v: *const u16) -> i32 {
        let name = wstr(n);
        let mut env = ENV.lock().unwrap();
        env.retain(|k, _| !k.eq_ignore_ascii_case(&name));
        if !v.is_null() {
            env.insert(name, wstr(v));
        }
        1
    }

    fn GetEnvironmentStringsW() -> *mut c_void {
        let mut w: Vec<u16> = ENV
            .lock()
            .unwrap()
            .iter()
            .flat_map(|(k, v)| wide(&format!("{k}={v}")).into_iter().chain([0]))
            .collect();
        w.push(0);
        let p = malloc(w.len() * 2);
        std::ptr::copy_nonoverlapping(w.as_ptr(), p as *mut u16, w.len());
        p
    }

    fn FreeEnvironmentStringsW(p: *mut c_void) -> i32 {
        free(p);
        1
    }

    fn GetStdHandle(n: u32) -> usize {
        match n as i32 {
            -10 => 0x10,
            -11 => 0x14,
            -12 => 0x18,
            _ => !0,
        }
    }

    fn SetStdHandle(n: u32, h: usize) -> i32 {
        let Some(o) = objects::get(h) else { return 0 };
        objects::put(GetStdHandle(n), o);
        1
    }

    fn GetConsoleMode(h: usize, m: *mut u32) -> i32 {
        if files::fd_of(h).is_some_and(|f| isatty(f.0) == 1) {
            *m = 7;
            1
        } else {
            set_error(6);
            0
        }
    }

    fn SetConsoleMode(h: usize, m: u32) -> i32 {
        1
    }

    fn GetConsoleOutputCP() -> u32 {
        65001
    }

    fn GetConsoleCP() -> u32 {
        65001
    }

    fn SetConsoleOutputCP(c: u32) -> i32 {
        1
    }

    fn SetConsoleCP(c: u32) -> i32 {
        1
    }

    fn SetConsoleCtrlHandler(f: usize, add: i32) -> i32 {
        1
    }

    fn WriteConsoleW(h: usize, b: *const u16, n: u32, done: *mut u32, r: usize) -> i32 {
        let text = wstrn(b, n as usize);
        let Some((fd, _k)) = files::fd_of(h) else {
            set_error(6);
            return 0;
        };
        crate::windows::crt::flush_all();
        write(fd, text.as_ptr() as *const c_void, text.len());
        if !done.is_null() {
            *done = n;
        }
        1
    }

    fn MultiByteToWideChar(cp: u32, f: u32, s: *const u8, n: i32, o: *mut u16, cap: i32) -> i32 {
        let n = if n < 0 { slen(s) + 1 } else { n as usize };
        let bytes = std::slice::from_raw_parts(s, n);
        let t = match std::str::from_utf8(bytes) {
            Ok(t) => wide(t),
            Err(_) if f & 8 != 0 => {
                set_error(1113);
                return 0;
            }
            Err(_) => wide(&String::from_utf8_lossy(bytes)),
        };
        if cap == 0 {
            return t.len() as i32;
        }
        if t.len() > cap as usize {
            set_error(122);
            return 0;
        }
        std::ptr::copy_nonoverlapping(t.as_ptr(), o, t.len());
        t.len() as i32
    }

    fn WideCharToMultiByte(
        cp: u32,
        f: u32,
        s: *const u16,
        n: i32,
        o: *mut u8,
        cap: i32,
        d: usize,
        used: *mut i32,
    ) -> i32 {
        let text = wstrn(s, if n < 0 { wlen(s) + 1 } else { n as usize });
        if !used.is_null() {
            *used = 0;
        }
        if cap == 0 {
            return text.len() as i32;
        }
        if text.len() > cap as usize {
            set_error(122);
            return 0;
        }
        std::ptr::copy_nonoverlapping(text.as_ptr(), o, text.len());
        text.len() as i32
    }

    fn GetACP() -> u32 {
        65001
    }

    fn GetOEMCP() -> u32 {
        65001
    }

    fn IsValidCodePage(c: u32) -> i32 {
        (c == 65001) as i32
    }

    fn GetCPInfo(c: u32, o: usize) -> i32 {
        std::ptr::write_bytes(o as *mut u8, 0, 20);
        write_at(o, 4u32);
        write_at(o + 4, b'?');
        1
    }

    fn IsDBCSLeadByte(c: u8) -> i32 {
        0
    }

    fn GetUserDefaultLCID() -> u32 {
        0x409
    }

    fn FormatMessageW(
        f: u32,
        src: usize,
        id: u32,
        lang: u32,
        b: *mut u16,
        n: u32,
        a: usize,
    ) -> u32 {
        let text = match id {
            0 => "The operation completed successfully.".into(),
            2 => "The system cannot find the file specified.".into(),
            3 => "The system cannot find the path specified.".into(),
            5 => "Access is denied.".into(),
            6 => "The handle is invalid.".into(),
            87 => "The parameter is incorrect.".into(),
            183 => "Cannot create a file when that file already exists.".into(),
            _ => format!("Windows error {id}."),
        } + "\r\n";
        if f & 0x100 != 0 {
            let p = malloc((text.len() + 1) * 2) as *mut u16;
            write_at(b as usize, p as usize);
            return put_wide(&text, p, text.len() as u32 + 1);
        }
        let r = put_wide(&text, b, n);
        if r > n {
            set_error(122);
            0
        } else {
            r
        }
    }

    fn ProcessPrng(b: *mut c_void, n: usize) -> i32 {
        let mut d = 0;
        while d < n {
            let result = getrandom(b.byte_add(d), n - d, 0);
            if result <= 0 {
                return 0;
            }
            d += result as usize;
        }
        1
    }

    fn CompareStringW(l: u32, flags: u32, a: *const u16, n: i32, b: *const u16, m: i32) -> i32 {
        let g = |p: *const u16, n: i32| {
            let text = if n < 0 { wstr(p) } else { wstrn(p, n as usize) };
            if flags & 1 != 0 {
                text.to_lowercase()
            } else {
                text
            }
        };
        g(a, n).cmp(&g(b, m)) as i32 + 2
    }

    fn lstrcmpiA(a: *const u8, b: *const u8) -> i32 {
        astr(a).to_lowercase().cmp(&astr(b).to_lowercase()) as i32
    }

    fn LCMapStringW(l: u32, f: u32, s: *const u16, n: i32, o: *mut u16, m: i32) -> i32 {
        let text = if n < 0 {
            wstr(s) + "\0"
        } else {
            wstrn(s, n as usize)
        };
        let t = wide(&if f & 0x100 != 0 {
            text.to_lowercase()
        } else if f & 0x200 != 0 {
            text.to_uppercase()
        } else {
            text
        });
        if m == 0 {
            return t.len() as i32;
        }
        if t.len() > m as usize {
            set_error(122);
            return 0;
        }
        std::ptr::copy_nonoverlapping(t.as_ptr(), o, t.len());
        t.len() as i32
    }

    fn GetStringTypeW(k: u32, s: *const u16, n: i32, o: *mut u16) -> i32 {
        let count = if n < 0 { wlen(s) + 1 } else { n as usize };
        for i in 0..count {
            let letter = char::from_u32(*s.add(i) as u32).unwrap_or('?');
            *o.add(i) = if k != 1 {
                0
            } else {
                (letter.is_uppercase() as u16)
                    | (letter.is_lowercase() as u16) << 1
                    | (letter.is_ascii_digit() as u16) << 2
                    | (letter.is_whitespace() as u16) << 3
                    | (letter.is_ascii_punctuation() as u16) << 4
                    | (letter.is_control() as u16) << 5
                    | (matches!(letter, ' ' | '\t') as u16) << 6
                    | (letter.is_ascii_hexdigit() as u16) << 7
                    | (letter.is_alphabetic() as u16) << 8
            };
        }
        1
    }

    fn IsValidLocale(l: u32, f: u32) -> i32 {
        (l == 0x409 || l == 0x7f) as i32
    }

    fn EnumSystemLocalesW(f: usize, k: u32) -> i32 {
        let s: Vec<u16> = "00000409\0".encode_utf16().collect();
        std::mem::transmute::<usize, extern "win64" fn(*const u16) -> i32>(f)(s.as_ptr());
        1
    }

    fn GetLocaleInfoW(l: u32, k: u32, o: *mut u16, n: i32) -> i32 {
        if k & 0x2000_0000 != 0 {
            let value: u32 = match k & 0xffff {
                0xb | 0x1004 => {
                    if k & 0xffff == 0xb {
                        437
                    } else {
                        1252
                    }
                }
                1 => 0x409,
                _ => 0,
            };
            if n >= 2 {
                write_at(o as usize, value);
            }
            return 2;
        }
        let text = match k & 0xffff {
            0xe => ".",
            0xf => ",",
            0x1004 => "1252",
            0xb => "437",
            0x59 => "en",
            0x5a => "US",
            0x5c => "en-US",
            _ => "",
        };
        let w: Vec<u16> = text.encode_utf16().chain([0]).collect();
        if n == 0 {
            return w.len() as i32;
        }
        if (n as usize) < w.len() {
            set_error(122);
            return 0;
        }
        std::ptr::copy_nonoverlapping(w.as_ptr(), o, w.len());
        w.len() as i32
    }

    fn ExpandEnvironmentStringsW(s: *const u16, o: *mut u16, n: u32) -> u32 {
        let text = wstr(s);
        let mut rest = String::new();
        let mut parts = text.split('%').peekable();
        let mut inside = false;
        while let Some(path) = parts.next() {
            if inside && parts.peek().is_some() {
                match std::env::var(path) {
                    Ok(value) => {
                        rest += &value;
                        inside = false;
                    }
                    Err(_) => {
                        rest += "%";
                        rest += path;
                    }
                }
            } else {
                if inside {
                    rest += "%";
                }
                rest += path;
                inside = true;
            }
        }
        let k = wide(&rest).len() as u32 + 1;
        if k <= n {
            put_wide(&rest, o, n);
        }
        k
    }

    fn MapViewOfFileEx(h: usize, access: u32, hi: u32, lo: u32, n: usize, at: usize) -> usize {
        MapViewOfFile(h, access, hi, lo, n)
    }

    fn ReadConsoleW(h: usize, b: usize, n: u32, got: *mut u32, c: usize) -> i32 {
        *got = 0;
        1
    }

    fn DeviceIoControl(
        h: usize,
        c: u32,
        i: usize,
        n: u32,
        o: usize,
        m: u32,
        got: *mut u32,
        ov: usize,
    ) -> i32 {
        set_error(1);
        0
    }

    fn InterlockedFlushSList(h: usize) -> usize {
        let a = &*(h as *const std::sync::atomic::AtomicUsize);
        a.swap(0, SeqCst)
    }

    fn UuidCreate(o: *mut c_void) -> u32 {
        ProcessPrng(o as _, 16);
        let p = o as *mut u8;
        *p.add(7) = *p.add(7) & 15 | 0x40;
        *p.add(8) = *p.add(8) & 0x3f | 0x80;
        0
    }

    fn RegOpenKeyExA(k: usize, s: usize, o: u32, r: u32, h: *mut usize) -> u32 {
        2
    }

    fn RegOpenKeyExW(k: usize, s: usize, o: u32, r: u32, h: *mut usize) -> u32 {
        2
    }

    fn RegQueryValueExA(k: usize, s: usize, r: usize, t: usize, d: usize, n: usize) -> u32 {
        2
    }

    fn RegQueryValueExW(k: usize, s: usize, r: usize, t: usize, d: usize, n: usize) -> u32 {
        2
    }

    fn RegEnumKeyExA(
        k: usize,
        i: u32,
        n: usize,
        c: usize,
        r: usize,
        a: usize,
        b: usize,
        t: usize,
    ) -> u32 {
        259
    }

    fn RegCloseKey(k: usize) -> u32 {
        0
    }

    fn CryptAcquireContextW(h: *mut usize, a: usize, b: usize, t: u32, f: u32) -> i32 {
        set_error(0x8009_0016);
        0
    }

    fn CryptReleaseContext(h: usize, f: u32) -> i32 {
        1
    }

    fn SystemFunction036(b: *mut c_void, n: u32) -> u8 {
        ProcessPrng(b, n as usize) as u8
    }

    fn BCryptGenRandom(h: usize, b: *mut c_void, n: u32, f: u32) -> u32 {
        ProcessPrng(b, n as usize);
        0
    }
}
