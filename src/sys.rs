#![allow(non_camel_case_types)]

use std::ffi::{c_char, c_int, c_long, c_void};
use std::fs::File;
use std::os::fd::{AsRawFd, FromRawFd, IntoRawFd, OwnedFd};
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::OnceLock;
use std::time::Duration;

use crate::order::*;

extern "C" {
    pub fn mmap(a: *mut c_void, l: usize, p: c_int, f: c_int, fd: c_int, o: i64) -> *mut c_void;
    pub fn munmap(a: *mut c_void, l: usize) -> c_int;
    pub fn mprotect(a: *mut c_void, l: usize, p: c_int) -> c_int;
    pub fn syscall(n: c_long, ...) -> c_long;
    pub fn open(p: *const c_char, f: c_int, ...) -> c_int;
    pub fn close(fd: c_int) -> c_int;
    pub fn dup(fd: c_int) -> c_int;
    pub fn read(fd: c_int, b: *mut c_void, n: usize) -> isize;
    pub fn write(fd: c_int, b: *const c_void, n: usize) -> isize;
    pub fn pread(fd: c_int, b: *mut c_void, n: usize, o: i64) -> isize;
    pub fn pwrite(fd: c_int, b: *const c_void, n: usize, o: i64) -> isize;
    pub fn lseek(fd: c_int, o: i64, w: c_int) -> i64;
    pub fn ftruncate(fd: c_int, n: i64) -> c_int;
    pub fn fsync(fd: c_int) -> c_int;
    pub fn isatty(fd: c_int) -> c_int;
    pub fn malloc(n: usize) -> *mut c_void;
    pub fn calloc(n: usize, m: usize) -> *mut c_void;
    pub fn realloc(p: *mut c_void, n: usize) -> *mut c_void;
    pub fn free(p: *mut c_void);
    pub fn malloc_usable_size(p: *mut c_void) -> usize;
    pub fn aligned_alloc(a: usize, n: usize) -> *mut c_void;
    pub fn getrandom(b: *mut c_void, n: usize, f: u32) -> isize;
    pub fn sigaction(s: c_int, a: *const SigAction, o: *mut SigAction) -> c_int;
    pub fn sigaltstack(a: *const StackT, o: *mut StackT) -> c_int;
    pub fn _exit(c: c_int) -> !;
    pub fn getpid() -> c_int;
    pub fn eventfd(value: u32, flags: c_int) -> c_int;
    pub fn memfd_create(n: *const c_char, f: u32) -> c_int;
    pub fn sendmsg(fd: c_int, m: *const MsgHdr, f: c_int) -> isize;
    pub fn recvmsg(fd: c_int, m: *mut MsgHdr, f: c_int) -> isize;
    pub fn futimens(fd: c_int, t: *const [i64; 4]) -> c_int;
    pub fn getpagesize() -> c_int;
    #[link_name = "poll"]
    pub fn wait_for_files(files: *mut c_void, count: usize, ms: c_int) -> c_int;
}

#[repr(C)]
pub struct SigAction {
    pub handler: usize,
    pub mask: [u64; 16],
    pub flags: c_int,
    pub restorer: usize,
}

#[repr(C)]
pub struct MsgHdr {
    pub name: usize,
    pub namelen: u32,
    pub iov: *const [usize; 2],
    pub iovlen: usize,
    pub ctl: *mut c_void,
    pub ctllen: usize,
    pub flags: c_int,
}

#[repr(C)]
pub struct StackT {
    pub sp: *mut c_void,
    pub flags: c_int,
    pub size: usize,
}

#[repr(C)]
#[cfg_attr(target_arch = "x86_64", repr(packed))]
#[derive(Clone, Copy, Default)]
pub struct EpollEvent {
    pub what: u32,
    pub id: u64,
}

#[cfg(target_arch = "x86_64")]
pub mod number {
    pub const GETTID: i64 = 186;
    pub const EXIT: i64 = 60;
    pub const FUTEX: i64 = 202;
    pub const TGKILL: i64 = 234;
    pub const PROCESS_VM_READV: i64 = 310;
}

#[cfg(target_arch = "aarch64")]
pub mod number {
    pub const GETTID: i64 = 178;
    pub const EXIT: i64 = 93;
    pub const FUTEX: i64 = 98;
    pub const TGKILL: i64 = 131;
    pub const PROCESS_VM_READV: i64 = 270;
}

const PIDFD_OPEN: i64 = 434;
const EPOLL_PWAIT2: i64 = 441;

pub const PROT_NONE: c_int = 0;
pub const PROT_RW: c_int = 3;
pub const PROT_EXEC: c_int = 4;
pub const PROT_RWX: c_int = 7;
pub const MAP_PRIVATE_ANON: c_int = 0x22;
pub const MAP_NORESERVE: c_int = 0x4000;
pub const MAP_FIXED_NOREPLACE: c_int = 0x100000;
pub const MAP_FAILED: *mut c_void = !0usize as *mut c_void;

pub fn errno() -> i32 {
    std::io::Error::last_os_error().raw_os_error().unwrap_or(0)
}

pub fn gettid() -> u32 {
    unsafe { syscall(number::GETTID) as u32 }
}

#[cfg(target_arch = "x86_64")]
pub unsafe fn set_gs(p: usize) {
    syscall(158, 0x1001 as c_long, p);
}

pub unsafe fn exit_thread() -> ! {
    syscall(number::EXIT, 0 as c_long);
    unreachable!()
}

#[repr(C)]
struct Watched {
    file: c_int,
    wanted: i16,
    seen: i16,
}

extern "C" {
    fn pipe2(ends: *mut c_int, flags: c_int) -> c_int;
    fn ppoll(files: *mut Watched, count: u64, time: *const [i64; 2], signals: usize) -> c_int;
    fn epoll_wait(queue: c_int, events: *mut EpollEvent, room: c_int, milliseconds: c_int)
        -> c_int;
}

static OLD_KERNEL: AtomicBool = AtomicBool::new(false);
const NOT_KNOWN: i32 = 38;
const NOT_ALLOWED: i32 = 1;
const CLOSE_ON_START: c_int = 0o2000000;

pub fn wait_for_events(queue: c_int, events: &mut [EpollEvent], left: Option<u64>) -> i64 {
    let time = left.map(|left| [(left / 1_000_000_000) as i64, (left % 1_000_000_000) as i64]);
    let time = time
        .as_ref()
        .map_or(std::ptr::null(), |time| time as *const [i64; 2]);
    if !OLD_KERNEL.load(Relaxed) {
        let count = unsafe {
            syscall(
                EPOLL_PWAIT2,
                queue as c_long,
                events.as_mut_ptr(),
                events.len(),
                time,
                0usize,
                8usize,
            )
        };
        if count >= 0 || errno() != NOT_KNOWN {
            return count;
        }
        OLD_KERNEL.store(true, Relaxed);
    }
    let mut watched = Watched {
        file: queue,
        wanted: 1,
        seen: 0,
    };
    let ready = unsafe { ppoll(&mut watched, 1, time, 0) };
    if ready <= 0 {
        return ready as i64;
    }
    unsafe { epoll_wait(queue, events.as_mut_ptr(), events.len() as c_int, 0) as i64 }
}

pub const CLOSE_ON_START_AND_NEVER_WAIT: c_int = 0x80800;

pub unsafe fn ring(bell: c_int) {
    write(bell, &1u64 as *const u64 as *const c_void, 8);
}

pub fn file_for_the_end_of(process: i32) -> Result<OwnedFd, i32> {
    let file = unsafe { syscall(PIDFD_OPEN, process as c_long, 0 as c_long) as c_int };
    if file >= 0 {
        return Ok(unsafe { OwnedFd::from_raw_fd(file) });
    }
    match errno() {
        NOT_KNOWN => bell_for_the_end_of(process),
        error => Err(error),
    }
}

fn bell_for_the_end_of(process: i32) -> Result<OwnedFd, i32> {
    const NO_SUCH_PROCESS: i32 = 3;
    const TIME_BETWEEN_LOOKS: Duration = Duration::from_millis(20);

    state_of(process).ok_or(NO_SUCH_PROCESS)?;
    let bell = unsafe { eventfd(0, CLOSE_ON_START_AND_NEVER_WAIT) };
    if bell < 0 {
        return Err(errno());
    }
    let bell = unsafe { OwnedFd::from_raw_fd(bell) };
    let ours = bell.try_clone().map_err(|_| errno())?;
    std::thread::spawn(move || {
        while state_of(process).is_some_and(|state| !matches!(state, b'Z' | b'X')) {
            std::thread::sleep(TIME_BETWEEN_LOOKS);
        }
        unsafe { ring(ours.as_raw_fd()) };
    });
    Ok(bell)
}

fn state_of(process: i32) -> Option<u8> {
    let line = std::fs::read(format!("/proc/{process}/stat")).ok()?;
    let end_of_the_name = line.iter().rposition(|byte| *byte == b')')?;
    line.get(end_of_the_name + 2).copied()
}

pub fn freebsd() -> Option<&'static str> {
    extern "C" {
        fn uname(names: *mut [[u8; 65]; 6]) -> c_int;
    }
    static VERSION: OnceLock<Option<String>> = OnceLock::new();
    let version = VERSION.get_or_init(|| {
        let mut names = [[0; 65]; 6];
        unsafe { uname(&mut names) };
        let text = String::from_utf8_lossy(&names[3]);
        let mut words = text.split([' ', '\0']);
        (words.next()? == "FreeBSD").then(|| format!("FreeBSD {}", words.next().unwrap_or("")))
    });
    version.as_deref()
}

fn folder_of_handles() -> &'static str {
    const FOLDERS: [&str; 2] = ["/proc/self/fd", "/dev/fd"];
    static FOLDER: OnceLock<&str> = OnceLock::new();
    FOLDER.get_or_init(|| {
        let example = File::open("/").map_or(0, IntoRawFd::into_raw_fd);
        let works = |folder: &&str| std::fs::read_link(format!("{folder}/{example}")).is_ok();
        let found = FOLDERS.into_iter().find(works).unwrap_or(FOLDERS[0]);
        unsafe { close(example) };
        found
    })
}

pub fn path_of(handle: c_int) -> String {
    format!("{}/{handle}", folder_of_handles())
}

pub fn name_of(handle: c_int) -> std::io::Result<PathBuf> {
    std::fs::read_link(path_of(handle))
}

pub fn open_handles() -> Vec<c_int> {
    numbers_in(folder_of_handles())
}

pub fn threads() -> Vec<u32> {
    numbers_in("/proc/self/task")
}

fn numbers_in<T: std::str::FromStr>(folder: &str) -> Vec<T> {
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
    entries
        .filter_map(|entry| entry.file_name().to_str()?.parse().ok())
        .collect()
}

pub unsafe fn read_carefully(from: usize, size: usize, to: usize) -> bool {
    let (own, other) = ([to, size], [from, size]);
    let count = syscall(
        number::PROCESS_VM_READV,
        getpid() as c_long,
        own.as_ptr(),
        1 as c_long,
        other.as_ptr(),
        1 as c_long,
        0 as c_long,
    );
    if count >= 0 || ![NOT_KNOWN, NOT_ALLOWED].contains(&errno()) {
        return count == size as i64;
    }
    read_through_pipe(from, size, to)
}

unsafe fn read_through_pipe(from: usize, size: usize, to: usize) -> bool {
    let mut ends = [0; 2];
    if pipe2(ends.as_mut_ptr(), CLOSE_ON_START) != 0 {
        return false;
    }
    let mut done = 0;
    while done < size {
        let part = (size - done).min(4096);
        let count = write(ends[1], (from + done) as *const c_void, part);
        if count <= 0 || read(ends[0], (to + done) as *mut c_void, count as usize) != count {
            break;
        }
        done += count as usize;
    }
    close(ends[0]);
    close(ends[1]);
    done == size
}

pub unsafe fn futex_wait(a: usize, value: u32, ms: u32) -> bool {
    let ts = [(ms / 1000) as i64, (ms % 1000) as i64 * 1_000_000];
    let t = if ms == u32::MAX {
        std::ptr::null()
    } else {
        ts.as_ptr()
    };
    !(syscall(number::FUTEX, a, 128 as c_long, value as c_long, t) < 0 && errno() == 110)
}

pub unsafe fn futex_wake(a: usize, n: i32) {
    syscall(number::FUTEX, a, 129 as c_long, n as c_long);
}

pub fn page_size() -> usize {
    static SIZE: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *SIZE.get_or_init(|| unsafe { getpagesize() } as usize)
}

pub fn page_start(address: usize) -> usize {
    address & !(page_size() - 1)
}

pub fn whole_pages(size: usize) -> usize {
    size.next_multiple_of(page_size())
}

pub fn own_base() -> usize {
    extern "C" {
        static __ehdr_start: u8;
    }
    &raw const __ehdr_start as usize
}
