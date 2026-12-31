use std::ffi::{c_char, c_int};

extern "C" {
    pub fn openat(d: c_int, p: *const c_char, f: c_int, ...) -> c_int;
    pub fn unlinkat(d: c_int, p: *const c_char, f: c_int) -> c_int;
    pub fn fcntl(f: c_int, c: c_int, ...) -> c_int;
    pub fn sysconf(n: c_int) -> i64;
    pub fn clock_gettime(c: c_int, t: *mut [i64; 2]) -> c_int;

    pub fn pthread_create(
        t: *mut usize,
        a: usize,
        f: extern "C" fn(usize) -> usize,
        p: usize,
    ) -> c_int;

    pub fn pthread_self() -> usize;
    pub fn pthread_setname_np(t: usize, n: *const c_char) -> c_int;
    pub fn pthread_key_create(k: *mut u32, d: usize) -> c_int;
    pub fn pthread_getspecific(k: u32) -> usize;
    pub fn pthread_setspecific(k: u32, v: usize) -> c_int;
    pub fn pthread_key_delete(k: u32) -> c_int;
    pub fn dladdr(a: usize, i: *mut usize) -> c_int;
    pub fn fsync(f: c_int) -> c_int;
    pub fn fallocate(f: c_int, m: c_int, o: i64, n: i64) -> c_int;
    pub fn exit(c: c_int) -> !;
    pub fn pthread_attr_setdetachstate(a: usize, d: c_int) -> c_int;
    pub fn pthread_attr_getdetachstate(a: usize, d: *mut c_int) -> c_int;
    pub fn pthread_attr_setstacksize(a: usize, n: usize) -> c_int;
    pub fn pthread_attr_getstacksize(a: usize, n: *mut usize) -> c_int;
    pub fn pthread_setcanceltype(t: c_int, o: *mut c_int) -> c_int;
    pub fn pthread_setcancelstate(t: c_int, o: *mut c_int) -> c_int;
    pub fn __register_atfork(a: usize, b: usize, c: usize, d: usize) -> c_int;
    pub fn sched_getcpu() -> c_int;
    pub fn pthread_kill(t: usize, s: c_int) -> c_int;
    pub fn madvise(a: usize, n: usize, w: c_int) -> c_int;
    pub fn getcwd(b: usize, n: usize) -> usize;
    pub fn realpath(p: *const c_char, o: usize) -> usize;
}

pub fn dup_cloexec(f: c_int) -> c_int {
    unsafe { fcntl(f, 1030, 0) }
}
