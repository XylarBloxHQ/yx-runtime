#![allow(non_camel_case_types)]

use std::ffi::{c_char, c_int, c_ulong, c_void};
use std::sync::OnceLock;

pub mod facts;
#[cfg(target_os = "freebsd")]
mod freebsd;
#[cfg(target_os = "linux")]
mod linux;
mod mail;
#[cfg(target_os = "freebsd")]
mod stand_in;

#[cfg(target_os = "freebsd")]
pub use freebsd::*;
#[cfg(target_os = "linux")]
pub use linux::*;
pub use mail::{message, process_behind, Attachments};

extern "C" {
    pub fn mmap(a: *mut c_void, l: usize, p: c_int, f: c_int, fd: c_int, o: i64) -> *mut c_void;
    pub fn munmap(a: *mut c_void, l: usize) -> c_int;
    pub fn mprotect(a: *mut c_void, l: usize, p: c_int) -> c_int;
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
    pub fn memfd_create(n: *const c_char, f: u32) -> c_int;
    pub fn sendmsg(fd: c_int, m: *const MsgHdr, f: c_int) -> isize;
    pub fn recvmsg(fd: c_int, m: *mut MsgHdr, f: c_int) -> isize;
    pub fn futimens(fd: c_int, t: *const [i64; 4]) -> c_int;
    pub fn getpagesize() -> c_int;
    #[link_name = "poll"]
    pub fn wait_for_files(files: *mut c_void, count: usize, ms: c_int) -> c_int;
    pub fn ioctl(file: c_int, what: c_ulong, ...) -> c_int;
    fn getsockopt(f: c_int, l: c_int, o: c_int, v: *mut c_void, n: *mut u32) -> c_int;
    fn setsockopt(f: c_int, l: c_int, o: c_int, v: *const c_void, n: u32) -> c_int;
    fn pipe2(ends: *mut c_int, flags: c_int) -> c_int;
    fn eventfd(value: u32, flags: c_int) -> c_int;
    fn timerfd_create(clock: c_int, flags: c_int) -> c_int;
    fn timerfd_settime(
        timer: c_int,
        flags: c_int,
        new: *const [i64; 4],
        old: *mut [i64; 4],
    ) -> c_int;
}

pub const PROT_NONE: c_int = 0;
pub const PROT_RW: c_int = 3;
pub const PROT_EXEC: c_int = 4;
pub const PROT_RWX: c_int = 7;
pub const MAP_FAILED: *mut c_void = !0usize as *mut c_void;

pub const UNIX: c_int = 1;
pub const PACKETS: c_int = 5;
pub const INTERRUPTED: i32 = 4;
pub const BROKEN_PIPE: i32 = 32;

pub const CAN_READ: u32 = 1;
pub const CAN_WRITE: u32 = 4;
pub const HAS_FAILED: u32 = 8;
pub const HAS_ENDED: u32 = 0x10;
pub const NOBODY_WRITES: u32 = 0x2000;
pub const ONE_TIME: u32 = 1 << 30;
pub const PER_CHANGE: u32 = 1 << 31;

pub fn errno() -> i32 {
    std::io::Error::last_os_error().raw_os_error().unwrap_or(0)
}

pub fn seconds_and_nanoseconds(time: u64) -> [i64; 2] {
    const SECOND: u64 = 1_000_000_000;
    [(time / SECOND) as i64, (time % SECOND) as i64]
}

pub fn new_bell() -> c_int {
    unsafe { eventfd(0, CLOSE_ON_START | NEVER_WAIT) }
}

pub unsafe fn ring(bell: c_int) {
    write(bell, &1u64 as *const u64 as *const c_void, 8);
}

pub fn new_timer(of_the_day: bool) -> c_int {
    let clock = if of_the_day { TIME_OF_DAY } else { STEADY_TIME };
    unsafe { timerfd_create(clock, CLOSE_ON_START | NEVER_WAIT) }
}

pub fn set_timer(timer: c_int, at_a_moment: bool, first: u64, every: u64) {
    let ([a, b], [c, d]) = (
        seconds_and_nanoseconds(every),
        seconds_and_nanoseconds(first),
    );
    unsafe {
        timerfd_settime(
            timer,
            at_a_moment as c_int,
            &[a, b, c, d],
            std::ptr::null_mut(),
        );
    }
}

fn count_in(file: c_int, what: c_ulong) -> i32 {
    let mut count = 0;
    unsafe { ioctl(file, what, &mut count as *mut c_int) };
    count
}

pub fn bytes_to_read(file: c_int) -> i32 {
    count_in(file, COUNT_TO_READ)
}

pub fn bytes_not_sent(file: c_int) -> i32 {
    count_in(file, COUNT_NOT_SENT)
}

pub fn socket_option(socket: c_int, option: c_int) -> i32 {
    let (mut value, mut size) = (0, 4);
    let to = &raw mut value as *mut c_void;
    unsafe { getsockopt(socket, SOCKET, option, to, &mut size) };
    value
}

pub fn new_pipe() -> Option<[c_int; 2]> {
    let mut ends = [0; 2];
    let result = unsafe { pipe2(ends.as_mut_ptr(), CLOSE_ON_START) };
    (result == 0).then_some(ends)
}

unsafe fn read_through_pipe(from: usize, size: usize, to: usize) -> bool {
    let Some(ends) = new_pipe() else {
        return false;
    };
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

pub unsafe fn futex_wait(address: usize, value: u32, ms: u32) -> bool {
    let time = (ms != u32::MAX).then(|| ms as u64 * 1_000_000);
    wait_at(address, value, time.map(Limit::For), false)
}

pub enum Limit {
    For(u64),
    Until(u64),
}

pub fn page_size() -> usize {
    static SIZE: OnceLock<usize> = OnceLock::new();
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

pub fn host_name() -> String {
    extern "C" {
        fn gethostname(to: *mut u8, room: usize) -> c_int;
    }
    let mut name = [0; 256];
    unsafe { gethostname(name.as_mut_ptr(), 255) };
    let end = name.iter().position(|byte| *byte == 0);
    String::from_utf8_lossy(&name[..end.unwrap_or(0)]).into()
}

fn numbers_in<T: std::str::FromStr>(folder: &str) -> Vec<T> {
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
    entries
        .filter_map(|entry| entry.file_name().to_str()?.parse().ok())
        .collect()
}
