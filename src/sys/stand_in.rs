use std::ffi::{c_char, c_int};

use super::{errno, NOT_KNOWN};

extern "C" {
    fn __error() -> *mut c_int;
    fn strerror_r(error: c_int, to: *mut u8, room: usize) -> c_int;
}

unsafe fn not_known() -> isize {
    *__error() = NOT_KNOWN;
    -1
}

#[no_mangle]
unsafe extern "C" fn __errno_location() -> *mut c_int {
    __error()
}

#[no_mangle]
unsafe extern "C" fn __xpg_strerror_r(error: c_int, to: *mut u8, room: usize) -> c_int {
    strerror_r(error, to, room)
}

#[no_mangle]
extern "C" fn gnu_get_libc_version() -> *const c_char {
    c"of FreeBSD".as_ptr()
}

#[no_mangle]
unsafe extern "C" fn syncfs(file: c_int) -> c_int {
    super::fsync(file)
}

#[no_mangle]
extern "C" fn prctl(_what: c_int, _value: usize) -> c_int {
    errno().min(0)
}

macro_rules! not_there_yet {
    ($($name:ident)*) => {$(
        #[no_mangle]
        unsafe extern "C" fn $name() -> isize {
            not_known()
        }
    )*};
}

not_there_yet! {
    renameat2 removexattr lremovexattr fremovexattr getxattr lgetxattr fgetxattr setxattr
    lsetxattr fsetxattr listxattr __register_atfork pthread_getattr_np fallocate
}

#[no_mangle]
static mut stdin: usize = 0;
#[no_mangle]
static mut stdout: usize = 0;
#[no_mangle]
static mut stderr: usize = 0;
