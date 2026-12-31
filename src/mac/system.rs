use crate::order::*;
use std::collections::HashMap;
use std::ffi::{c_char, c_int, c_void, CString};
use std::sync::atomic::{AtomicI32, AtomicU32, AtomicUsize};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::cpu::caller::madvise;
use super::cpu::{block, clock, linux, signals};
use super::foundation::temporary;
use super::{image_at, images, native, pages};
use crate::sys::{self, futex_wait, futex_wake, gettid};
use crate::util::*;

pub static ARGS: OnceLock<[usize; 4]> = OnceLock::new();

extern "C" {
    static environ: *mut *mut c_char;
    #[cfg(target_os = "linux")]
    fn stat(p: *const c_char, s: *mut u8) -> c_int;
    #[cfg(target_os = "linux")]
    fn lstat(p: *const c_char, s: *mut u8) -> c_int;
    #[cfg(target_os = "linux")]
    fn fstat(f: c_int, s: *mut u8) -> c_int;
    #[cfg(target_os = "linux")]
    fn fstatat(d: c_int, p: *const c_char, s: *mut u8, f: c_int) -> c_int;
    #[cfg(target_os = "linux")]
    fn readdir(d: usize) -> *const u8;
    #[cfg(target_os = "linux")]
    fn pthread_attr_destroy(a: *mut u64) -> c_int;
    #[cfg(target_os = "linux")]
    fn pthread_getattr_np(t: usize, a: *mut u64) -> c_int;
    fn pthread_attr_getstack(a: *const u64, b: *mut usize, n: *mut usize) -> c_int;
    #[cfg_attr(target_os = "freebsd", link_name = "__error")]
    fn __errno_location() -> *mut c_int;
    #[cfg_attr(target_os = "freebsd", link_name = "strerror_r")]
    fn __xpg_strerror_r(e: c_int, b: *mut u8, n: usize) -> c_int;
    fn __cxa_thread_atexit_impl(f: usize, o: usize, d: usize) -> c_int;
}

#[macro_export]
macro_rules! apis_c {
    ($(fn $n:ident($($a:ident: $t:ty),* $(,)?) $(-> $r:ty)? $b:block)*) => {
        $(
            #[allow(non_snake_case, unused_variables)]
            pub unsafe extern "C" fn $n($($a: $t),*) $(-> $r)? $b
        )*

        pub fn list(v: &mut std::collections::HashMap<&'static str, usize>) {
            $(v.insert(stringify!($n), $n as *const () as usize);)*
        }
    };
}

const SAME: &str = "abort abs access acos acosf acosh acoshf asin asinf asinh asinhf atan atan2 \
                    atan2f atanf atanh atanhf atof atoi atol atoll bsearch calloc cbrt cbrtf ceil \
                    ceilf chdir close closedir copysign copysignf cos cosf cosh coshf difftime \
                    dirfd div dup dup2 erf erfc erfcf erff execvp exp exp2 exp2f expf expm1 \
                    expm1f fabs fabsf fchmod fchown fdim floor floorf fma fmaf fmal fmax fmaxf \
                    fmin fminf fmod fmodf fork free frexp frexpf frexpl fsync ftruncate getegid \
                    getenv geteuid getgid gethostname getpagesize getpid getppid gettimeofday \
                    getuid gmtime gmtime_r hypot hypotf ilogb isatty labs ldexp ldexpf ldexpl \
                    lgamma link lldiv llround llroundf llroundl localtime localtime_r log log10 \
                    log10f log1p log1pf log2 log2f logb logf lround lroundf lseek malloc memchr \
                    memcmp memcpy memmem memmove memset mkdir mkdtemp mkstemp mktime modf modff \
                    mprotect munlock munmap nan nanf nanosleep nearbyint nextafter nextafterf \
                    pause perror pipe posix_memalign pow powf powl pread printf \
                    pthread_attr_destroy pthread_attr_init pthread_detach pthread_equal \
                    pthread_exit pthread_join pthread_self putchar puts pwrite qsort rand rand_r \
                    random read readlink realloc remainderf remove remquof rename rint rintf \
                    rmdir round roundf roundl sched_yield scalbn scalbnf setenv sin sinf sinh \
                    sinhf snprintf sprintf sqrt sqrtf srand srandom sscanf stpcpy stpncpy \
                    strcasecmp strcat strchr strcmp strcpy strcspn strftime strlen \
                    strncasecmp strncat strncmp strncpy strnlen strpbrk strrchr strsep \
                    strspn strstr strtod strtof strtok strtok_r strtol strtold strtoll strtoul \
                    strtoull symlink system tan tanf tanh tanhf tgamma time tolower toupper trunc \
                    truncate truncf umask unlink unsetenv usleep vprintf vsnprintf vsprintf \
                    vsscanf wcscmp wcscpy wcslen wcsncpy wmemchr wmemcmp wmemcpy wmemmove wmemset \
                    write writev readv __divti3 __udivti3 __modti3 __umodti3 __mulsc3 \
                    __muldc3 __floattidf asctime asctime_r ctime ctime_r \
                    timegm tzset getpgid getpgrp setpgid getlogin_r sync nice";

const ALIAS: &[(&str, &str)] = &[
    ("opendir$INODE64", "opendir"),
    ("fdopendir$INODE64", "fdopendir"),
    ("close$NOCANCEL", "close"),
    ("__exp10", "exp10"),
    ("__exp10f", "exp10f"),
    ("write$NOCANCEL", "write"),
    ("read$NOCANCEL", "read"),
];

pub const TLV: usize = 0x2000;
pub const OWN_STACK: usize = 24;

pub unsafe fn thread_start() {
    thread_local! {
        static ON: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }
    if ON.replace(true) {
        return;
    }
    let t = sys::calloc(1, 0x4000) as usize;
    write_at(t, t);
    block::set(t);
    if signals::NEEDS_OWN_STACK {
        super::posix::signal::use_own_stack();
    }

    unsafe extern "C" fn end(pointer: usize) {
        let key = *KEY.get().unwrap();
        if read_at::<usize>(pointer + 8) < 3 {
            write_at(pointer + 8, read_at::<usize>(pointer + 8) + 1);
            ext::pthread_setspecific(key, pointer);
            return;
        }
        THREADS
            .lock()
            .unwrap()
            .retain(|thread| thread.handle != ext::pthread_self());
        for i in 0..images().len().min(0x400) {
            let p: usize = read_at(pointer + TLV + i * 8);
            if p != 0 {
                sys::free(p as *mut _);
            }
        }
        if signals::NEEDS_OWN_STACK {
            super::posix::signal::drop_own_stack();
        }
        block::set(0);
        sys::free(pointer as *mut _);
    }

    static KEY: OnceLock<u32> = OnceLock::new();
    let key = *KEY.get_or_init(|| {
        let mut k = 0;
        ext::pthread_key_create(&mut k, end as *const () as usize);
        k
    });
    ext::pthread_setspecific(key, t);
    THREADS.lock().unwrap().push(Thread {
        handle: ext::pthread_self(),
        number: tid(),
        name: String::new(),
    });
}

struct Thread {
    handle: usize,
    number: u32,
    name: String,
}

static THREADS: std::sync::Mutex<Vec<Thread>> = std::sync::Mutex::new(Vec::new());

pub fn all_threads() -> Vec<u32> {
    let mut numbers = sys::threads();
    if numbers.is_empty() {
        let known = THREADS.lock().unwrap();
        numbers = known.iter().map(|thread| thread.number).collect();
    }
    numbers
}

pub fn thread_name(number: u32) -> Option<String> {
    let known = THREADS.lock().unwrap();
    let thread = known.iter().find(|thread| thread.number == number)?;
    (!thread.name.is_empty()).then(|| thread.name.clone())
}

pub fn thread_number(t: usize) -> u32 {
    if t == 0 || t == unsafe { ext::pthread_self() } {
        return tid();
    }
    THREADS
        .lock()
        .unwrap()
        .iter()
        .find(|thread| thread.handle == t)
        .map_or(0, |thread| thread.number)
}

pub fn thread_handle(count: u32) -> usize {
    THREADS
        .lock()
        .unwrap()
        .iter()
        .find(|thread| thread.number == count)
        .map_or(0, |thread| thread.handle)
}

pub unsafe extern "C" fn tlv_new(id: usize) -> usize {
    let (address, n, size) = images()[id].tls.unwrap_or((0, 0, 16));
    let pointer = sys::aligned_alloc(64, (size + 127) & !63) as usize;
    std::ptr::write_bytes(pointer as *mut u8, 0, size);
    std::ptr::copy_nonoverlapping(address as *const u8, pointer as *mut u8, n);
    write_at(block::current() + TLV + id * 8, pointer);
    pointer
}

thread_local! {
    static TID: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

pub fn tid() -> u32 {
    TID.with(|t| {
        let value = t.get();
        if value != 0 {
            return value;
        }
        let v = gettid();
        t.set(v);
        v
    })
}

#[cfg(target_os = "linux")]
pub fn is_main() -> bool {
    static M: AtomicU32 = AtomicU32::new(0);
    let m = M.load(Relaxed);
    tid()
        == if m != 0 {
            m
        } else {
            let p = unsafe { sys::getpid() } as u32;
            M.store(p, Relaxed);
            p
        }
}

#[cfg(target_os = "freebsd")]
pub fn is_main() -> bool {
    unsafe { libc::pthread_main_np() == 1 }
}

pub unsafe fn sleep_on(a: usize, value: u32, until: Option<u64>) -> bool {
    crate::host::wait_until(a, value, until, false)
}

static END: Mutex<Vec<(usize, usize)>> = Mutex::new(vec![]);

pub fn at_end(f: usize, a: usize) {
    END.lock().unwrap().push((f, a));
}

pub fn quit(c: i32) -> ! {
    static CODE: AtomicI32 = AtomicI32::new(0);

    extern "C" {
        fn atexit(f: extern "C" fn()) -> i32;
        fn fflush(f: usize) -> i32;
    }

    extern "C" fn last() {
        loop {
            let f = END.lock().unwrap().pop();
            let Some((f, a)) = f else { break };
            unsafe { std::mem::transmute::<usize, extern "C" fn(usize)>(f)(a) }
        }

        let (sender, receiver) = std::sync::mpsc::channel();
        if std::thread::Builder::new()
            .spawn(move || {
                unsafe {
                    fflush(0);
                }
                sender.send(()).ok();
            })
            .is_ok()
        {
            receiver
                .recv_timeout(std::time::Duration::from_secs(1))
                .ok();
        }
        unsafe { sys::_exit(CODE.load(Relaxed)) }
    }
    super::metal::end();
    CODE.store(c, Relaxed);
    unsafe {
        atexit(last);
        ext::exit(c)
    }
}

fn leave(code: i32) -> ! {
    super::metal::end();
    unsafe { sys::_exit(code) }
}

const ERR: &[(i32, i32)] = &[
    (11, 35),
    (35, 11),
    (36, 63),
    (37, 77),
    (38, 78),
    (39, 66),
    (40, 62),
    (42, 91),
    (43, 90),
    (60, 99),
    (61, 96),
    (62, 101),
    (63, 98),
    (66, 71),
    (67, 97),
    (71, 100),
    (72, 95),
    (74, 94),
    (75, 84),
    (84, 92),
    (87, 68),
    (88, 38),
    (89, 39),
    (90, 40),
    (91, 41),
    (92, 42),
    (93, 43),
    (94, 44),
    (95, 102),
    (96, 46),
    (97, 47),
    (98, 48),
    (99, 49),
    (100, 50),
    (101, 51),
    (102, 52),
    (103, 53),
    (104, 54),
    (105, 55),
    (106, 56),
    (107, 57),
    (108, 58),
    (109, 59),
    (110, 60),
    (111, 61),
    (112, 64),
    (113, 65),
    (114, 37),
    (115, 36),
    (116, 70),
    (122, 69),
    (125, 89),
    (130, 105),
    (131, 104),
];

pub fn to_mac(e: i32) -> i32 {
    #[cfg(target_os = "freebsd")]
    return match e {
        libc::ENOTSUP => 45,
        _ => e,
    };
    #[cfg(target_os = "linux")]
    ERR.iter().find(|x| x.0 == e).map_or(e, |x| x.1)
}

thread_local! {
    static E: std::cell::Cell<i32> = const { std::cell::Cell::new(0) };
}

pub unsafe fn fail(e: i32) -> i32 {
    *__errno_location() = 0;
    E.set(e);
    -1
}

pub fn to_linux(e: i32) -> i32 {
    #[cfg(target_os = "freebsd")]
    return match e {
        45 => libc::ENOTSUP,
        102 => libc::EOPNOTSUPP,
        _ => e,
    };
    #[cfg(target_os = "linux")]
    {
        if e == 45 {
            return 95;
        }
        if e == 93 {
            return 61;
        }
        ERR.iter().find(|x| x.1 == e).map_or(e, |x| x.0)
    }
}

#[cfg(target_os = "freebsd")]
const OPEN_FLAGS: &[(i32, i32)] = &[
    (4, libc::O_NONBLOCK),
    (8, libc::O_APPEND),
    (0x80, libc::O_SYNC),
    (0x100, libc::O_NOFOLLOW),
    (0x200, libc::O_CREAT),
    (0x400, libc::O_TRUNC),
    (0x800, libc::O_EXCL),
    (0x2_0000, libc::O_NOCTTY),
    (0x10_0000, libc::O_DIRECTORY),
    (0x100_0000, libc::O_CLOEXEC),
];

#[cfg(target_os = "linux")]
const OPEN_FLAGS: &[(i32, i32)] = &[
    (4, 0x800),
    (8, 0x400),
    (0x80, 0x10_1000),
    (0x100, linux::NO_FOLLOW),
    (0x200, 0x40),
    (0x400, 0x200),
    (0x800, 0x80),
    (0x2_0000, 0x100),
    (0x10_0000, linux::DIRECTORY),
    (0x100_0000, 0x8_0000),
];

pub fn open_flags(flags: i32) -> i32 {
    OPEN_FLAGS
        .iter()
        .filter(|(mac, _)| flags & mac != 0)
        .fold(flags & 3, |flags, (_, host)| flags | host)
}

fn from_flags(flags: i32) -> i32 {
    (flags & 3)
        | if flags & open_flags(4) != 0 { 4 } else { 0 }
        | if flags & open_flags(8) != 0 { 8 } else { 0 }
}

pub fn folder_fd(d: i32) -> i32 {
    #[cfg(target_os = "freebsd")]
    const CURRENT: i32 = libc::AT_FDCWD;
    #[cfg(target_os = "linux")]
    const CURRENT: i32 = -100;
    if d == -2 {
        CURRENT
    } else {
        d
    }
}

fn is_uptime(clock: i32) -> bool {
    matches!(clock, 8 | 9)
}

#[cfg(target_os = "freebsd")]
fn clock_number(c: i32) -> i32 {
    match c {
        0 => libc::CLOCK_REALTIME,
        12 => libc::CLOCK_PROCESS_CPUTIME_ID,
        16 => libc::CLOCK_THREAD_CPUTIME_ID,
        _ => libc::CLOCK_MONOTONIC,
    }
}

#[cfg(target_os = "linux")]
fn clock_number(c: i32) -> i32 {
    match c {
        0 => 0,
        4 | 5 => 4,
        6 => 7,
        12 => 2,
        16 => 3,
        _ => 1,
    }
}

pub unsafe fn put_stat(result: i32, list: &[u64; 18], pointer: usize) -> i32 {
    if result != 0 {
        return result;
    }
    let owner = linux::owner(list);
    std::ptr::write_bytes(pointer as *mut u8, 0, 144);
    write_at(pointer, list[0] as u32);
    write_at(pointer + 4, owner.mode as u16);
    write_at(pointer + 6, owner.links as u16);
    write_at(pointer + 8, list[1]);
    write_at(pointer + 16, owner.user);
    write_at(pointer + 20, owner.group);
    write_at(pointer + 24, owner.device as u32);
    write_at(
        pointer + 32,
        [
            list[9], list[10], list[11], list[12], list[13], list[14], list[13], list[14],
        ],
    );
    write_at(pointer + 96, list[6]);
    write_at(pointer + 104, list[8]);
    write_at(pointer + 112, list[7] as u32);
    0
}

pub fn uptime() -> u64 {
    let mut t = [0; 2];
    unsafe {
        ext::clock_gettime(sys::CLOCK_MONOTONIC, &mut t);
    }
    t[0] as u64 * 1_000_000_000 + t[1] as u64
}

pub unsafe fn atomic_at(a: usize) -> &'static AtomicU32 {
    &*(a as *const AtomicU32)
}

unsafe fn lock(m: usize, tryit: bool) -> i32 {
    let (s, own, me) = (atomic_at(m + 8), atomic_at(m + 12), tid());
    if s.compare_exchange(0, 1, Acquire, Relaxed).is_ok() {
        own.store(me, Relaxed);
        return 0;
    }
    if own.load(Relaxed) == me {
        match read_at::<u32>(m) & 15 {
            2 => {
                write_at(m + 16, read_at::<u32>(m + 16) + 1);
                return 0;
            }
            1 if !tryit => return 11,
            _ => {}
        }
    }
    if tryit {
        return 16;
    }
    for _ in 0..100 {
        std::hint::spin_loop();
        if s.load(Relaxed) == 0 {
            break;
        }
    }
    while s.swap(2, Acquire) != 0 {
        futex_wait(m + 8, 2, u32::MAX);
    }
    own.store(me, Relaxed);
    0
}

unsafe fn unlock(m: usize) -> i32 {
    if matches!(read_at::<u32>(m) & 15, 1 | 2) && atomic_at(m + 12).load(Relaxed) != tid() {
        return 1;
    }
    let d: u32 = read_at(m + 16);
    if d > 0 {
        write_at(m + 16, d - 1);
        return 0;
    }
    atomic_at(m + 12).store(0, Relaxed);
    if atomic_at(m + 8).swap(0, Release) == 2 {
        futex_wake(m + 8, 1);
    }
    0
}

unsafe fn cond_wait(c: usize, m: usize, until: Option<u64>) -> i32 {
    atomic_at(c + 12).fetch_add(1, SeqCst);
    let atomic = atomic_at(c + 8).load(SeqCst);
    unlock(m);
    let ok = sleep_on(c + 8, atomic, until);
    atomic_at(c + 12).fetch_sub(1, SeqCst);
    lock(m, false);
    if ok {
        0
    } else {
        60
    }
}

unsafe fn cond_signal(c: usize, count: i32) -> i32 {
    if atomic_at(c + 12).load(SeqCst) != 0 {
        atomic_at(c + 8).fetch_add(1, SeqCst);
        futex_wake(c + 8, count);
    }
    0
}

unsafe fn take_rwlock(l: usize, write: bool, tryit: bool) -> i32 {
    loop {
        let atomic = atomic_at(l + 8).load(SeqCst);
        if if write {
            atomic == 0
        } else {
            atomic >> 31 == 0
        } {
            if atomic_at(l + 8)
                .compare_exchange(
                    atomic,
                    if write { 1 << 31 } else { atomic + 1 },
                    SeqCst,
                    SeqCst,
                )
                .is_ok()
            {
                return 0;
            }
            continue;
        }
        if tryit {
            return 16;
        }
        atomic_at(l + 12).fetch_add(1, SeqCst);
        futex_wait(l + 8, atomic, u32::MAX);
        atomic_at(l + 12).fetch_sub(1, SeqCst);
    }
}

struct Start {
    function: usize,
    argument: usize,
}

extern "C" fn trampoline(pointer: usize) -> usize {
    unsafe {
        let start = Box::from_raw(pointer as *mut Start);
        let (f, a) = (start.function, start.argument);
        drop(start);
        thread_start();
        let r = std::mem::transmute::<usize, extern "C" fn(usize) -> usize>(f)(a);
        r
    }
}

static SCHED: std::sync::Mutex<Vec<(usize, i32, i32)>> = std::sync::Mutex::new(Vec::new());
static ADDED: std::sync::Mutex<Vec<usize>> = std::sync::Mutex::new(Vec::new());
static SYSTEM: [usize; 2] = [0; 2];

thread_local! {
    static DL: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

pub unsafe fn give(bytes: &[u8]) -> usize {
    let pointer = super::malloc(bytes.len() + 1);
    std::ptr::copy_nonoverlapping(bytes.as_ptr(), pointer as *mut u8, bytes.len());
    write_at(pointer + bytes.len(), 0u8);
    pointer
}

pub unsafe extern "C" fn madvise_from(a: usize, count: usize, w: c_int, from: usize) -> c_int {
    let own = || {
        image_at(from).is_some_and(|(_, image)| {
            image
                .path
                .file_name()
                .is_some_and(|f| f.to_string_lossy().starts_with("libmimalloc"))
        })
    };
    let k = match w {
        0..=3 => w,
        4 if own() => 4,
        5 | 7 => 4,
        10 => 21,
        _ => return 0,
    };
    ext::madvise(a, count, k)
}

unsafe fn host_stack(thread: usize) -> (usize, usize) {
    #[cfg(target_os = "linux")]
    {
        let mut attrs = [0u64; 8];
        let (mut base, mut size) = (0, 0);
        if pthread_getattr_np(thread, attrs.as_mut_ptr()) == 0 {
            pthread_attr_getstack(attrs.as_ptr(), &mut base, &mut size);
            pthread_attr_destroy(attrs.as_mut_ptr());
        }
        (base, size)
    }
    #[cfg(target_os = "freebsd")]
    {
        let mut attrs = std::mem::MaybeUninit::uninit();
        let (mut base, mut size) = (std::ptr::null_mut(), 0);
        if libc::pthread_attr_init(attrs.as_mut_ptr()) == 0 {
            let mut attrs = attrs.assume_init();
            if libc::pthread_attr_get_np(thread as libc::pthread_t, &mut attrs) == 0 {
                libc::pthread_attr_getstack(&attrs, &mut base, &mut size);
            }
            libc::pthread_attr_destroy(&mut attrs);
        }
        (base as usize, size)
    }
}

apis_c! {
    fn __error() -> *mut c_int {
        let errno = __errno_location();
        if *errno != 0 {
            E.set(to_mac(*errno));
            *errno = 0;
        }
        E.with(|e| e.as_ptr())
    }

    fn strerror_r(e: c_int, b: *mut u8, n: usize) -> c_int {
        __xpg_strerror_r(to_linux(e), b, n)
    }

    fn _NSGetArgc() -> usize {
        &ARGS.get().unwrap()[0] as *const _ as usize
    }

    fn _NSGetArgv() -> usize {
        &ARGS.get().unwrap()[1] as *const _ as usize
    }

    fn _NSGetEnviron() -> usize {
        &ARGS.get().unwrap()[2] as *const _ as usize
    }

    fn _NSGetExecutablePath(b: *mut u8, n: *mut u32) -> c_int {
        let path = images()[0].path.to_string_lossy().into_owned();
        if *n as usize <= path.len() {
            *n = path.len() as u32 + 1;
            return -1;
        }
        put_ansi(&path, b, *n);
        0
    }

    fn _dyld_image_count() -> u32 {
        images().len() as u32
    }

    fn _dyld_get_image_header(i: u32) -> usize {
        images().get(i as usize).map_or(0, |m| m.base)
    }

    fn _dyld_get_image_vmaddr_slide(i: u32) -> usize {
        images().get(i as usize).map_or(0, |m| m.slide)
    }

    fn _dyld_get_image_name(i: u32) -> usize {
        images()
            .get(i as usize)
            .map_or(0, |m| m.name.as_ptr() as usize)
    }

    fn dyld_stub_binder() {
        eprintln!("yx: lazy linking was not expected");
        sys::_exit(134)
    }

    fn _tlv_atexit(f: usize, o: usize) {
        __cxa_thread_atexit_impl(f, o, &ARGS as *const _ as usize);
    }

    fn __cxa_atexit(f: usize, a: usize, d: usize) -> c_int {
        at_end(f, a);
        0
    }

    fn atexit(f: usize) -> c_int {
        __cxa_atexit(f, 0, 0)
    }

    fn exit(c: c_int) {
        quit(c)
    }

    fn _exit(c: c_int) {
        leave(c)
    }

    fn _Exit(c: c_int) {
        leave(c)
    }

    fn __stack_chk_fail() {
        eprintln!("yx: the program damaged its own stack");
        sys::_exit(134)
    }

    fn __bzero(p: *mut u8, n: usize) {
        std::ptr::write_bytes(p, 0, n)
    }

    fn bzero(p: *mut u8, n: usize) {
        std::ptr::write_bytes(p, 0, n)
    }

    fn __memcpy_chk(d: *mut u8, s: *const u8, n: usize, m: usize) -> *mut u8 {
        std::ptr::copy(s, d, n.min(m));
        d
    }

    fn __memmove_chk(d: *mut u8, s: *const u8, n: usize, m: usize) -> *mut u8 {
        std::ptr::copy(s, d, n.min(m));
        d
    }

    fn __memset_chk(d: *mut u8, c: c_int, n: usize, m: usize) -> *mut u8 {
        std::ptr::write_bytes(d, c as u8, n.min(m));
        d
    }

    fn memset_pattern16(d: *mut u8, p: *const u8, n: usize) {
        for i in 0..n {
            *d.add(i) = *p.add(i & 15);
        }
    }

    fn arc4random() -> u32 {
        let mut v = 0u32;
        sys::getrandom(&mut v as *mut u32 as *mut c_void, 4, 0);
        v
    }

    fn arc4random_uniform(n: u32) -> u32 {
        if n < 2 {
            return 0;
        }
        let low = n.wrapping_neg() % n;
        loop {
            let value = arc4random();
            if value >= low {
                return value % n;
            }
        }
    }

    fn strdup(s: *const u8) -> usize {
        give(std::slice::from_raw_parts(s, slen(s)))
    }

    fn strndup(s: *const u8, n: usize) -> usize {
        let k = (0..n).position(|i| *s.add(i) == 0).unwrap_or(n);
        give(std::slice::from_raw_parts(s, k))
    }

    fn getcwd(b: usize, n: usize) -> usize {
        if b != 0 {
            return ext::getcwd(b, n);
        }
        let mut t = [0u8; 4096];
        if ext::getcwd(t.as_mut_ptr() as usize, 4096) == 0 {
            return 0;
        }
        give(&t[..slen(t.as_ptr())])
    }

    fn realpath(p: *const c_char, o: usize) -> usize {
        let mut t = [0u8; 4097];
        if ext::realpath(p, t.as_mut_ptr() as usize) == 0 {
            return 0;
        }
        let n = slen(t.as_ptr());
        if o == 0 {
            return give(&t[..n]);
        }
        std::ptr::copy_nonoverlapping(t.as_ptr(), o as *mut u8, n + 1);
        o
    }

    fn arc4random_buf(b: *mut c_void, n: usize) {
        CCRandomGenerateBytes(b, n);
    }

    fn CCRandomGenerateBytes(b: *mut c_void, n: usize) -> c_int {
        let mut d = 0;
        while d < n {
            let result = sys::getrandom(b.byte_add(d), n - d, 0);
            if result <= 0 {
                return -1;
            }
            d += result as usize;
        }
        0
    }

    fn open(p: *const c_char, f: c_int, m: u32) -> c_int {
        sys::open(p, open_flags(f), m)
    }

    fn openat(d: c_int, p: *const c_char, f: c_int, m: u32) -> c_int {
        ext::openat(folder_fd(d), p, open_flags(f), m)
    }

    fn unlinkat(d: c_int, p: *const c_char, f: c_int) -> c_int {
        #[cfg(target_os = "linux")]
        const REMOVE_DIRECTORY: i32 = 0x200;
        #[cfg(target_os = "freebsd")]
        const REMOVE_DIRECTORY: i32 = libc::AT_REMOVEDIR;
        ext::unlinkat(folder_fd(d), p, if f & 0x80 != 0 { REMOVE_DIRECTORY } else { 0 })
    }

    fn fcntl(fd: c_int, c: c_int, a: usize) -> c_int {
        #[cfg(target_os = "linux")]
        let (duplicate_cloexec, get_owner, set_owner) = (1030, 9, 8);
        #[cfg(target_os = "freebsd")]
        let (duplicate_cloexec, get_owner, set_owner) = (libc::F_DUPFD_CLOEXEC, libc::F_GETOWN, libc::F_SETOWN);
        match c {
            0 | 1 => ext::fcntl(fd, c, a),
            2 => ext::fcntl(fd, 2, a),
            3 => {
                let result = ext::fcntl(fd, 3, 0);
                if result < 0 {
                    result
                } else {
                    from_flags(result)
                }
            }
            4 => ext::fcntl(fd, 4, open_flags(a as i32)),
            51 => sys::fsync(fd),
            67 => ext::fcntl(fd, duplicate_cloexec, a),
            50 => match sys::name_of(fd) {
                Ok(link) => {
                    put_ansi(&link.to_string_lossy(), a as *mut u8, 1024);
                    0
                }
                Err(_) => -1,
            },
            5 => ext::fcntl(fd, get_owner, a),
            6 => ext::fcntl(fd, set_owner, a),
            7..=9 => record_lock(fd, c - 2, a),
            42 => preallocate(fd, a),
            85 => ext::fsync(fd),
            44 | 45 | 48 | 55 | 73 | 74 => 0,
            _ => fail(22),
        }
    }

    fn mmap(a: *mut c_void, n: usize, p: c_int, f: c_int, fd: c_int, o: i64) -> *mut c_void {
        let anon = f & 0x1000 != 0;
        let place = sys::mmap(
            a,
            n,
            p,
            (f & (0x03 | sys::MAP_FIXED))
                | if anon { sys::MAP_ANON } else { 0 }
                | if f & 0x40 != 0 { sys::MAP_NORESERVE } else { 0 },
            if anon { -1 } else { fd },
            o,
        );
        if anon && place != sys::MAP_FAILED {
            pages::large_for_memory(place as usize, n);
        }
        place
    }

    fn confstr(n: c_int, b: *mut u8, len: usize) -> usize {
        let text = match n {
            65536..=65538 => temporary(),
            _ => return 0,
        };
        if !b.is_null() && len > 0 {
            put_ansi(&text, b, len as u32);
        }
        text.len() + 1
    }

    fn sysconf(n: c_int) -> i64 {
        #[cfg(target_os = "freebsd")]
        {
            if n == 200 {
                return (super::posix::info::memory() / sys::page_size() as u64) as i64;
            }
            let key = match n {
                1 => libc::_SC_ARG_MAX,
                2 => libc::_SC_CHILD_MAX,
                3 => libc::_SC_CLK_TCK,
                4 => libc::_SC_NGROUPS_MAX,
                5 => libc::_SC_OPEN_MAX,
                6 => libc::_SC_JOB_CONTROL,
                7 => libc::_SC_SAVED_IDS,
                8 => libc::_SC_VERSION,
                26 => libc::_SC_STREAM_MAX,
                27 => libc::_SC_TZNAME_MAX,
                29 => libc::_SC_PAGESIZE,
                56 => libc::_SC_IOV_MAX,
                57 => libc::_SC_NPROCESSORS_CONF,
                58 => libc::_SC_NPROCESSORS_ONLN,
                70 => libc::_SC_GETGR_R_SIZE_MAX,
                71 => libc::_SC_GETPW_R_SIZE_MAX,
                72 => libc::_SC_HOST_NAME_MAX,
                85 => libc::_SC_LOGIN_NAME_MAX,
                86 => libc::_SC_THREAD_DESTRUCTOR_ITERATIONS,
                93 => libc::_SC_THREAD_STACK_MIN,
                _ => return fail(22) as i64,
            };
            return libc::sysconf(key) as i64;
        }
        #[cfg(target_os = "linux")]
        {
        let k = match n {
            1 => 0,
            2 => 1,
            3 => 2,
            4 => 3,
            5 => 4,
            6 => return 1,
            7 => return 1,
            8 => return 200112,
            26 => 5,
            27 => 6,
            29 => 30,
            56 => 60,
            57 => 83,
            58 => 84,
            70 => 69,
            71 => 70,
            72 => 180,
            85 => 73,
            86 => 74,
            93 => 75,
            200 => 85,
            _ => {
                fail(22);
                return -1;
            }
        };
        ext::sysconf(k)
        }
    }

    fn clock_gettime(c: c_int, t: *mut [i64; 2]) -> c_int {
        if is_uptime(c) {
            let now = clock::mac_uptime();
            *t = [(now / 1_000_000_000) as i64, (now % 1_000_000_000) as i64];
            return 0;
        }
        ext::clock_gettime(clock_number(c), t)
    }

    fn clock_gettime_nsec_np(c: c_int) -> u64 {
        if is_uptime(c) {
            return clock::mac_uptime();
        }
        let mut t = [0; 2];
        ext::clock_gettime(clock_number(c), &mut t);
        t[0] as u64 * 1_000_000_000 + t[1] as u64
    }

    fn mach_absolute_time() -> u64 {
        clock::now()
    }

    fn mach_continuous_time() -> u64 {
        let mut t = [0; 2];
        ext::clock_gettime(clock_number(6), &mut t);
        clock::from_uptime(t[0] as u64 * 1_000_000_000 + t[1] as u64)
    }

    fn mach_wait_until(t: u64) -> c_int {
        let v = AtomicU32::new(0);
        let t = clock::to_uptime(t);
        while uptime() < t {
            sleep_on(v.as_ptr() as usize, 0, Some(t));
        }
        0
    }

    fn mach_timebase_info(o: *mut [u32; 2]) -> c_int {
        *o = clock::timebase();
        0
    }

    fn pthread_create(t: *mut usize, a: usize, f: usize, p: usize) -> c_int {
        to_mac(ext::pthread_create(
            t,
            a,
            trampoline,
            Box::into_raw(Box::new(Start { function: f, argument: p })) as usize,
        ))
    }

    fn pthread_setname_np(n: *const c_char) -> c_int {
        let text = astr(n as *const u8);
        let own = tid();
        if let Some(thread) = THREADS.lock().unwrap().iter_mut().find(|t| t.number == own) {
            thread.name = text.chars().take(63).collect();
        }
        let s = CString::new(
            text.chars()
                .take(15)
                .filter(|c| c.is_ascii())
                .collect::<String>(),
        )
        .unwrap();
        ext::pthread_setname_np(ext::pthread_self(), s.as_ptr())
    }

    fn pthread_getname_np(thread: usize, to: *mut u8, room: usize) -> c_int {
        let number = thread_number(thread);
        if number == 0 {
            return 3;
        }
        let name = thread_name(number).unwrap_or_default();
        put_ansi(&name, to, room as u32);
        0
    }

    fn pthread_threadid_np(t: usize, o: *mut u64) -> c_int {
        let n = thread_number(t);
        if n == 0 {
            return 3;
        }
        *o = n as u64;
        0
    }

    fn pthread_mach_thread_np(t: usize) -> u32 {
        thread_number(t)
    }

    fn pthread_from_mach_thread_np(n: u32) -> usize {
        thread_handle(n)
    }

    fn pthread_get_stackaddr_np(t: usize) -> usize {
        let (base, size) = host_stack(t);
        base.saturating_add(size)
    }

    fn pthread_get_stacksize_np(t: usize) -> usize {
        host_stack(t).1
    }

    fn pthread_main_np() -> c_int {
        is_main() as c_int
    }

    fn pthread_set_qos_class_self_np(q: u32, r: c_int) -> c_int {
        0
    }

    fn pthread_key_create(k: *mut usize, d: usize) -> c_int {
        let mut n = 0;
        let r = ext::pthread_key_create(&mut n, d);
        *k = n as usize;
        to_mac(r)
    }

    fn pthread_key_delete(k: usize) -> c_int {
        ext::pthread_key_delete(k as u32)
    }

    fn pthread_getspecific(k: usize) -> usize {
        ext::pthread_getspecific(k as u32)
    }

    fn pthread_setspecific(k: usize, v: usize) -> c_int {
        ext::pthread_setspecific(k as u32, v)
    }

    fn pthread_mutexattr_init(a: usize) -> c_int {
        write_at(a, 0u64);
        0
    }

    fn pthread_mutexattr_destroy(a: usize) -> c_int {
        0
    }

    fn pthread_mutexattr_settype(a: usize, t: c_int) -> c_int {
        write_at(a + 4, t);
        0
    }

    fn pthread_mutexattr_gettype(a: usize, t: *mut c_int) -> c_int {
        *t = read_at(a + 4);
        0
    }

    fn pthread_mutexattr_setpolicy_np(a: usize, p: c_int) -> c_int {
        0
    }

    fn pthread_mutexattr_setprotocol(a: usize, p: c_int) -> c_int {
        0
    }

    fn pthread_mutexattr_setpshared(a: usize, p: c_int) -> c_int {
        if p == 1 {
            45
        } else {
            0
        }
    }

    fn pthread_attr_setdetachstate(a: usize, d: c_int) -> c_int {
        to_mac(ext::pthread_attr_setdetachstate(a, (d == 2) as c_int))
    }

    fn pthread_attr_getdetachstate(a: usize, d: *mut c_int) -> c_int {
        let r = ext::pthread_attr_getdetachstate(a, d);
        *d += 1;
        r
    }

    fn pthread_attr_setstacksize(a: usize, n: usize) -> c_int {
        ext::pthread_attr_setstacksize(a, n.max(0x10000))
    }

    fn pthread_attr_getstacksize(a: usize, n: *mut usize) -> c_int {
        ext::pthread_attr_getstacksize(a, n)
    }

    fn pthread_attr_setschedparam(a: usize, p: *const c_int) -> c_int {
        0
    }

    fn pthread_attr_getschedparam(a: usize, p: *mut c_int) -> c_int {
        *p = 31;
        0
    }

    fn pthread_attr_setschedpolicy(a: usize, p: c_int) -> c_int {
        if matches!(p, 1 | 2 | 4) {
            0
        } else {
            22
        }
    }

    fn pthread_attr_setinheritsched(a: usize, p: c_int) -> c_int {
        0
    }

    fn pthread_attr_set_qos_class_np(a: usize, q: u32, r: c_int) -> c_int {
        0
    }

    fn pthread_setschedparam(t: usize, p: c_int, s: *const c_int) -> c_int {
        if !matches!(p, 1 | 2 | 4) {
            return 22;
        }
        let mut sched = SCHED.lock().unwrap();
        sched.retain(|x| x.0 != t);
        if sched.len() < 256 {
            sched.push((t, p, *s));
        }
        0
    }

    fn pthread_getschedparam(t: usize, p: *mut c_int, s: *mut c_int) -> c_int {
        let sched = SCHED.lock().unwrap();
        let (a, b) = sched.iter().find(|x| x.0 == t).map_or((1, 31), |x| (x.1, x.2));
        *p = a;
        *s = b;
        0
    }

    fn sched_get_priority_min(p: c_int) -> c_int {
        15
    }

    fn sched_get_priority_max(p: c_int) -> c_int {
        47
    }

    fn pthread_get_qos_class_np(t: usize, q: *mut u32, r: *mut c_int) -> c_int {
        if !q.is_null() {
            *q = 0x15;
        }
        if !r.is_null() {
            *r = 0;
        }
        0
    }

    fn qos_class_self() -> u32 {
        if is_main() {
            0x21
        } else {
            0x15
        }
    }

    fn pthread_setcanceltype(t: c_int, o: *mut c_int) -> c_int {
        let mut value = 0;
        let result = ext::pthread_setcanceltype((t == 0) as c_int, &mut value);
        if !o.is_null() {
            *o = if value == 0 { 2 } else { 0 };
        }
        to_mac(result)
    }

    fn pthread_setcancelstate(t: c_int, o: *mut c_int) -> c_int {
        let mut value = 0;
        let result = ext::pthread_setcancelstate((t == 0) as c_int, &mut value);
        if !o.is_null() {
            *o = (value == 0) as c_int;
        }
        to_mac(result)
    }

    fn pthread_atfork(a: usize, b: usize, c: usize) -> c_int {
        #[cfg(target_os = "linux")]
        return ext::__register_atfork(a, b, c, 0);
        #[cfg(target_os = "freebsd")]
        {
            let callback = |p: usize| (p != 0).then(|| std::mem::transmute::<usize, unsafe extern "C" fn()>(p));
            libc::pthread_atfork(callback(a), callback(b), callback(c))
        }
    }

    fn pthread_cpu_number_np(o: *mut usize) -> c_int {
        *o = ext::sched_getcpu().max(0) as usize;
        0
    }

    fn pthread_kill(t: usize, s: c_int) -> c_int {
        to_mac(ext::pthread_kill(t, super::posix::signal::to_linux(s)))
    }

    fn pthread_yield_np() {
        std::thread::yield_now();
    }

    fn pthread_jit_write_protect_np(on: c_int) {}

    fn pthread_jit_write_protect_supported_np() -> c_int {
        0
    }

    fn pthread_mutex_init(m: usize, a: usize) -> c_int {
        write_at(m, [0u64; 3]);
        let t = if a == 0 { 0 } else { read_at::<u32>(a + 4) };
        write_at(
            m,
            match t {
                1 => 0x32AA_ABA1u64,
                2 => 0x32AA_ABA2,
                _ => 0x32AA_ABA7,
            },
        );
        0
    }

    fn pthread_mutex_destroy(m: usize) -> c_int {
        0
    }

    fn pthread_mutex_lock(m: usize) -> c_int {
        lock(m, false)
    }

    fn pthread_mutex_trylock(m: usize) -> c_int {
        lock(m, true)
    }

    fn pthread_mutex_unlock(m: usize) -> c_int {
        unlock(m)
    }

    fn pthread_condattr_init(a: usize) -> c_int {
        0
    }

    fn pthread_condattr_destroy(a: usize) -> c_int {
        0
    }

    fn pthread_cond_init(c: usize, a: usize) -> c_int {
        write_at(c, [0x3CB0_B1BBu64, 0]);
        0
    }

    fn pthread_cond_destroy(c: usize) -> c_int {
        0
    }

    fn pthread_cond_signal(c: usize) -> c_int {
        cond_signal(c, 1)
    }

    fn pthread_cond_broadcast(c: usize) -> c_int {
        cond_signal(c, i32::MAX)
    }

    fn pthread_cond_wait(c: usize, m: usize) -> c_int {
        cond_wait(c, m, None)
    }

    fn pthread_cond_timedwait_relative_np(c: usize, m: usize, t: *const [i64; 2]) -> c_int {
        let t = *t;
        cond_wait(
            c,
            m,
            Some(
                uptime()
                    + (t[0].clamp(0, 1 << 32) as u64 * 1_000_000_000).saturating_add_signed(t[1]),
            ),
        )
    }

    fn pthread_cond_timedwait(c: usize, m: usize, t: *const [i64; 2]) -> c_int {
        let t = *t;
        let end = Duration::new(t[0].clamp(0, 1 << 33) as u64, t[1] as u32);
        let left = end.saturating_sub(SystemTime::now().duration_since(UNIX_EPOCH).unwrap());
        if left.is_zero() {
            return 60;
        }
        cond_wait(c, m, Some(uptime() + left.as_nanos() as u64))
    }

    fn pthread_rwlock_init(l: usize, a: usize) -> c_int {
        write_at(l, [0x2DA8_B3B4u64, 0]);
        0
    }

    fn pthread_rwlock_destroy(l: usize) -> c_int {
        0
    }

    fn pthread_rwlock_rdlock(l: usize) -> c_int {
        take_rwlock(l, false, false)
    }

    fn pthread_rwlock_wrlock(l: usize) -> c_int {
        take_rwlock(l, true, false)
    }

    fn pthread_rwlock_tryrdlock(l: usize) -> c_int {
        take_rwlock(l, false, true)
    }

    fn pthread_rwlock_trywrlock(l: usize) -> c_int {
        take_rwlock(l, true, true)
    }

    fn pthread_rwlock_unlock(l: usize) -> c_int {
        if atomic_at(l + 8).load(SeqCst) >> 31 != 0 {
            atomic_at(l + 8).store(0, SeqCst);
        } else {
            atomic_at(l + 8).fetch_sub(1, SeqCst);
        }
        if atomic_at(l + 12).load(SeqCst) > 0 {
            futex_wake(l + 8, i32::MAX);
        }
        0
    }

    fn pthread_once(o: usize, f: extern "C" fn()) -> c_int {
        loop {
            match atomic_at(o + 8).compare_exchange(0, 1, SeqCst, SeqCst) {
                Ok(_) => {
                    f();
                    atomic_at(o + 8).store(2, SeqCst);
                    futex_wake(o + 8, i32::MAX);
                    return 0;
                }
                Err(2) => return 0,
                Err(v) => {
                    futex_wait(o + 8, v, u32::MAX);
                }
            }
        }
    }

    fn os_unfair_lock_lock(l: usize) {
        if atomic_at(l).compare_exchange(0, 1, Acquire, Relaxed).is_err() {
            while atomic_at(l).swap(2, Acquire) != 0 {
                futex_wait(l, 2, u32::MAX);
            }
        }
    }

    fn os_unfair_lock_trylock(l: usize) -> bool {
        atomic_at(l).compare_exchange(0, 1, Acquire, Relaxed).is_ok()
    }

    fn os_unfair_lock_unlock(l: usize) {
        if atomic_at(l).swap(0, Release) == 2 {
            futex_wake(l, 1);
        }
    }

    fn dlopen(p: *const u8, mask: c_int) -> usize {
        if p.is_null() {
            return !1;
        }
        let name = astr(p);
        let no = |e: String| {
            let e = CString::new(e).unwrap_or_default().into_raw() as usize;
            DL.with(|d| d.set(e));
            0
        };

        if super::is_system(&name) {
            return if name.contains("/PrivateFrameworks/") {
                no(format!("dlopen({name}): not on this system"))
            } else {
                SYSTEM.as_ptr() as usize
            };
        }
        let have = images().len();
        let from = images()[0].path.clone();
        let path = super::locate(&name, &from, &["@executable_path".into()])
            .and_then(|p| p.canonicalize().ok());
        let loaded = |l: &[&'static super::Image]| {
            path.as_ref()
                .and_then(|p| l.iter().find(|i| i.path == *p).map(|i| i.base))
        };
        if let Some(b) = loaded(&images()) {
            return b;
        }
        let Some(p) = path.clone().filter(|_| mask & 0x10 == 0) else {
            return no(format!("dlopen({name}): file not found"));
        };
        match super::load(&p) {
            Err(e) => no(format!("dlopen({name}): {e}")),
            Ok(i) => {
                super::objc::run_loads();
                let new = images()[have..].to_vec();
                for f in ADDED.lock().unwrap().clone() {
                    for i in &new {
                        std::mem::transmute::<usize, extern "C" fn(usize, usize)>(f)(
                            i.base, i.slide,
                        );
                    }
                }
                super::start(i, &mut (0..have).collect(), ARGS.get().unwrap());
                images()[i].base
            }
        }
    }

    fn dlsym(h: usize, n: *const u8) -> usize {
        fn deep(i: usize, text: &str, seen: &mut Vec<usize>) -> Option<usize> {
            if seen.contains(&i) {
                return None;
            }
            seen.push(i);
            let image = images()[i];
            image.exports.get(text).copied().or_else(|| {
                image.libs.iter().find_map(|lib| {
                    if let super::Lib::Own(l) = lib {
                        deep(*l, text, seen)
                    } else {
                        None
                    }
                })
            })
        }
        let name = astr(n);
        let text = format!("_{name}");
        let list = images();
        let a = if h as isize == -5 {
            list[0].exports.get(&text).copied()
        } else if let Some(i) = list.iter().position(|m| m.base == h) {
            deep(i, &text, &mut vec![])
        } else {
            super::find(&text)
        };
        a.map(super::swapped).unwrap_or_else(|| {
            let e = CString::new(format!("dlsym: {name} was not found"))
                .unwrap()
                .into_raw() as usize;
            DL.with(|d| d.set(e));
            0
        })
    }

    fn dlclose(h: usize) -> c_int {
        0
    }

    fn dlerror() -> usize {
        DL.with(|d| d.replace(0))
    }

    fn _dyld_register_func_for_add_image(f: usize) {
        ADDED.lock().unwrap().push(f);
        for i in images() {
            std::mem::transmute::<usize, extern "C" fn(usize, usize)>(f)(i.base, i.slide);
        }
    }

    fn _dyld_register_func_for_remove_image(f: usize) {}

    fn dladdr(a: usize, i: *mut [usize; 4]) -> c_int {
        let Some((_, image)) = image_at(a) else {
            return ext::dladdr(a, i as *mut usize);
        };

        static NAMES: std::sync::Mutex<Option<HashMap<usize, usize>>> = std::sync::Mutex::new(None);
        let (n, at) = image
            .exports
            .iter()
            .filter(|e| *e.1 <= a)
            .max_by_key(|e| *e.1)
            .map_or((0, 0), |(name, at)| {
                (
                    *NAMES
                        .lock()
                        .unwrap()
                        .get_or_insert_default()
                        .entry(*at)
                        .or_insert_with(|| {
                            CString::new(name.strip_prefix('_').unwrap_or(name))
                                .unwrap()
                                .into_raw() as usize
                        }),
                    *at,
                )
            });
        *i = [image.name.as_ptr() as usize, image.base, n, at];
        1
    }
}

#[cfg(target_os = "freebsd")]
unsafe fn record_lock(fd: c_int, command: c_int, a: usize) -> c_int {
    let kind: i16 = read_at(a + 20);
    let mut lock: libc::flock = std::mem::zeroed();
    lock.l_type = match kind {
        1 => libc::F_RDLCK as i16,
        2 => libc::F_UNLCK as i16,
        3 => libc::F_WRLCK as i16,
        _ => return fail(22),
    };
    lock.l_start = read_at(a);
    lock.l_len = read_at(a + 8);
    lock.l_pid = read_at(a + 16);
    lock.l_whence = read_at(a + 22);
    let native = match command {
        5 => libc::F_GETLK,
        6 => libc::F_SETLK,
        _ => libc::F_SETLKW,
    };
    let result = libc::fcntl(fd, native, &mut lock as *mut libc::flock);
    if result == 0 && command == 5 {
        write_at(a, lock.l_start);
        write_at(a + 8, lock.l_len);
        write_at(a + 16, lock.l_pid);
        let kind: i16 = match lock.l_type {
            libc::F_RDLCK => 1,
            libc::F_WRLCK => 3,
            _ => 2,
        };
        write_at(a + 20, [kind, lock.l_whence]);
    }
    result
}

#[cfg(target_os = "linux")]
unsafe fn record_lock(fd: c_int, c: c_int, a: usize) -> c_int {
    let (start, len, pid, kind, base): (i64, i64, i32, i16, i16) = (
        read_at(a),
        read_at(a + 8),
        read_at(a + 16),
        read_at(a + 20),
        read_at(a + 22),
    );
    if !(1..=3).contains(&kind) {
        return fail(22);
    }
    let mut list = [0i64; 4];
    let p = list.as_mut_ptr() as usize;
    write_at(p, [[0i16, 2, 1][kind as usize - 1], base]);
    list[1] = start;
    list[2] = len;
    write_at(p + 24, pid);
    let result = ext::fcntl(fd, c, p);
    if result == 0 && c == 5 {
        write_at(a, [list[1], list[2]]);
        write_at(a + 16, read_at::<i32>(p + 24));
        write_at(
            a + 20,
            [
                [1i16, 3, 2][(read_at::<i16>(p) as usize).min(2)],
                read_at::<i16>(p + 2),
            ],
        );
    }
    result
}

#[cfg(target_os = "freebsd")]
unsafe fn preallocate(fd: c_int, a: usize) -> c_int {
    let mut stat = std::mem::MaybeUninit::<libc::stat>::uninit();
    if libc::fstat(fd, stat.as_mut_ptr()) != 0 {
        return -1;
    }
    let size = stat.assume_init().st_size;
    let (place, start, count): (i32, i64, i64) = (read_at(a + 4), read_at(a + 8), read_at(a + 16));
    let offset = if place == 3 {
        size.checked_add(start)
    } else {
        Some(start)
    };
    let Some(offset) = offset else {
        return fail(libc::EOVERFLOW);
    };
    if offset.checked_add(count).is_none_or(|end| end > size) {
        return fail(45);
    }
    let error = libc::posix_fallocate(fd, offset, count);
    if error != 0 {
        return fail(to_mac(error));
    }
    write_at(a + 24, count);
    0
}

#[cfg(target_os = "linux")]
unsafe fn preallocate(fd: c_int, a: usize) -> c_int {
    let mut list = [0; 18];
    if fstat(fd, list.as_mut_ptr() as *mut u8) != 0 {
        return -1;
    }
    let (place, off, n): (i32, i64, i64) = (read_at(a + 4), read_at(a + 8), read_at(a + 16));
    if ext::fallocate(fd, 1, off + if place == 3 { list[6] as i64 } else { 0 }, n) != 0 {
        return -1;
    }
    write_at(a + 24, n);
    0
}

use super::ext;

#[cfg(target_os = "linux")]
unsafe extern "C" fn mac_stat(p: *const c_char, o: usize) -> c_int {
    let mut l = [0; 18];
    put_stat(stat(p, l.as_mut_ptr() as *mut u8), &l, o)
}

#[cfg(target_os = "linux")]
unsafe extern "C" fn mac_lstat(p: *const c_char, o: usize) -> c_int {
    let mut l = [0; 18];
    put_stat(lstat(p, l.as_mut_ptr() as *mut u8), &l, o)
}

#[cfg(target_os = "linux")]
unsafe extern "C" fn mac_fstat(f: c_int, o: usize) -> c_int {
    let mut l = [0; 18];
    put_stat(fstat(f, l.as_mut_ptr() as *mut u8), &l, o)
}

#[cfg(target_os = "linux")]
unsafe extern "C" fn mac_fstatat(
    d: c_int,
    pointer: *const c_char,
    o: usize,
    flags: c_int,
) -> c_int {
    let mut list = [0; 18];
    put_stat(
        fstatat(
            folder_fd(d),
            pointer,
            list.as_mut_ptr() as *mut u8,
            if flags & 0x20 != 0 { 0x100 } else { 0 },
        ),
        &list,
        o,
    )
}

#[cfg(target_os = "freebsd")]
unsafe fn freebsd_stat(call: impl FnOnce(*mut libc::stat) -> c_int, out: usize) -> c_int {
    let mut buffer = std::mem::MaybeUninit::uninit();
    let result = call(buffer.as_mut_ptr());
    if result != 0 {
        return result;
    }
    let stat = buffer.assume_init();
    std::ptr::write_bytes(out as *mut u8, 0, 144);
    write_at(out, stat.st_dev as u32);
    write_at(out + 4, stat.st_mode as u16);
    write_at(out + 6, stat.st_nlink as u16);
    write_at(out + 8, stat.st_ino as u64);
    write_at(out + 16, stat.st_uid);
    write_at(out + 20, stat.st_gid);
    write_at(out + 24, stat.st_rdev as u32);
    write_at(
        out + 32,
        [
            stat.st_atime as i64,
            stat.st_atime_nsec as i64,
            stat.st_mtime as i64,
            stat.st_mtime_nsec as i64,
            stat.st_ctime as i64,
            stat.st_ctime_nsec as i64,
            stat.st_birthtime as i64,
            stat.st_birthtime_nsec as i64,
        ],
    );
    write_at(out + 96, stat.st_size as i64);
    write_at(out + 104, stat.st_blocks as i64);
    write_at(out + 112, stat.st_blksize as u32);
    write_at(out + 116, stat.st_flags);
    write_at(out + 120, stat.st_gen as u32);
    0
}

#[cfg(target_os = "freebsd")]
unsafe extern "C" fn mac_stat(p: *const c_char, out: usize) -> c_int {
    freebsd_stat(|s| libc::stat(p, s), out)
}

#[cfg(target_os = "freebsd")]
unsafe extern "C" fn mac_lstat(p: *const c_char, out: usize) -> c_int {
    freebsd_stat(|s| libc::lstat(p, s), out)
}

#[cfg(target_os = "freebsd")]
unsafe extern "C" fn mac_fstat(fd: c_int, out: usize) -> c_int {
    freebsd_stat(|s| libc::fstat(fd, s), out)
}

#[cfg(target_os = "freebsd")]
unsafe extern "C" fn mac_fstatat(fd: c_int, p: *const c_char, out: usize, flags: c_int) -> c_int {
    let flags = if flags & 0x20 != 0 {
        libc::AT_SYMLINK_NOFOLLOW
    } else {
        0
    };
    freebsd_stat(|s| libc::fstatat(folder_fd(fd), p, s, flags), out)
}

pub unsafe extern "C" fn mac_readdir(d: usize) -> usize {
    thread_local! {
        static B: std::cell::UnsafeCell<[u64; 132]> =
            const { std::cell::UnsafeCell::new([0; 132]) };
    }
    #[cfg(target_os = "linux")]
    let (inode, offset, kind, name, len) = {
        let e = readdir(d) as usize;
        if e == 0 {
            return 0;
        }
        let name = (e + 19) as *const u8;
        (
            read_at::<u64>(e),
            read_at::<u64>(e + 8),
            read_at::<u8>(e + 18),
            name,
            slen(name),
        )
    };
    #[cfg(target_os = "freebsd")]
    let (inode, offset, kind, name, len) = {
        let entry = libc::readdir(d as *mut libc::DIR);
        let Some(e) = entry.as_ref() else {
            return 0;
        };
        (
            e.d_fileno as u64,
            e.d_off as u64,
            e.d_type,
            e.d_name.as_ptr().cast(),
            e.d_namlen as usize,
        )
    };
    let o = B.with(|b| b.get() as usize);
    let len = len.min(1023);
    write_at(o, inode);
    write_at(o + 8, offset);
    write_at(o + 16, 1048u16);
    write_at(o + 18, len as u16);
    write_at(o + 20, kind);
    std::ptr::copy_nonoverlapping(name, (o + 21) as *mut u8, len);
    write_at(o + 21 + len, 0u8);
    o
}

#[cfg(target_os = "freebsd")]
unsafe extern "C" fn exp10(value: f64) -> f64 {
    10.0_f64.powf(value)
}

#[cfg(target_os = "freebsd")]
unsafe extern "C" fn exp10f(value: f32) -> f32 {
    10.0_f32.powf(value)
}

pub fn table() -> HashMap<&'static str, usize> {
    let mut map = HashMap::new();
    for name in SAME.split(' ') {
        let a = native(name);
        if a != 0 {
            map.insert(name, a);
        }
    }
    for (message, line) in ALIAS {
        let a = native(line);
        if a != 0 {
            map.insert(message, a);
        }
    }
    #[cfg(target_os = "freebsd")]
    {
        map.insert("__exp10", exp10 as *const () as usize);
        map.insert("__exp10f", exp10f as *const () as usize);
    }
    list(&mut map);
    super::unwind::list(&mut map);
    for (name, f) in [
        ("stat$INODE64", mac_stat as *const () as usize),
        ("lstat$INODE64", mac_lstat as *const () as usize),
        ("fstat$INODE64", mac_fstat as *const () as usize),
        ("fstatat$INODE64", mac_fstatat as *const () as usize),
        ("readdir$INODE64", mac_readdir as *const () as usize),
        ("_tlv_bootstrap", block::variable as *const () as usize),
        ("madvise", madvise as *const () as usize),
        ("realpath$DARWIN_EXTSN", realpath as *const () as usize),
    ] {
        map.insert(name, f);
    }

    static VARS: [AtomicUsize; 5] = [const { AtomicUsize::new(0) }; 5];
    let set = |i: usize, v: usize| {
        VARS[i].store(v, SeqCst);
        &VARS[i] as *const _ as usize
    };
    map.insert("__stack_chk_guard", set(3, 0x5bd1_e995_9e37_7900));
    map.insert("vm_page_size", set(4, sys::page_size()));
    map.insert("environ", &raw const environ as usize);
    map
}
