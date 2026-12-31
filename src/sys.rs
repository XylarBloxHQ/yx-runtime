#![allow(non_camel_case_types)]

use std::ffi::{c_char, c_int, c_long, c_void};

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
    pub fn memfd_create(n: *const c_char, f: u32) -> c_int;
    pub fn sendmsg(fd: c_int, m: *const MsgHdr, f: c_int) -> isize;
    pub fn recvmsg(fd: c_int, m: *mut MsgHdr, f: c_int) -> isize;
    pub fn futimens(fd: c_int, t: *const [i64; 4]) -> c_int;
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
    unsafe { syscall(186) as u32 }
}

pub unsafe fn set_gs(p: usize) {
    syscall(158, 0x1001 as c_long, p);
}

pub unsafe fn exit_thread() -> ! {
    syscall(60, 0 as c_long);
    unreachable!()
}

pub unsafe fn futex_wait(a: usize, value: u32, ms: u32) -> bool {
    let ts = [(ms / 1000) as i64, (ms % 1000) as i64 * 1_000_000];
    let t = if ms == u32::MAX {
        std::ptr::null()
    } else {
        ts.as_ptr()
    };
    !(syscall(202, a, 128 as c_long, value as c_long, t) < 0 && errno() == 110)
}

pub unsafe fn futex_wake(a: usize, n: i32) {
    syscall(202, a, 129 as c_long, n as c_long);
}

pub fn own_base() -> usize {
    extern "C" {
        static __ehdr_start: u8;
    }
    &raw const __ehdr_start as usize
}
