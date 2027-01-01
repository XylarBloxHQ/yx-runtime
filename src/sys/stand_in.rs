use std::ffi::{c_char, c_int};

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
    0
}
