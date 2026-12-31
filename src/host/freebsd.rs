use std::ffi::{c_int, c_ulong, c_void};

extern "C" {
    fn pthread_getthreadid_np() -> c_int;
    #[cfg(target_arch = "x86_64")]
    fn amd64_set_gsbase(base: *mut c_void) -> c_int;

    fn _umtx_op(
        word: *mut c_void,
        operation: c_int,
        value: c_ulong,
        size: usize,
        timeout: *const UmtxTime,
    ) -> c_int;
}

pub const MAP_ANON: c_int = 0x1000;
pub const MAP_FIXED_NOREPLACE: c_int = super::MAP_FIXED | 0x4000; // MAP_EXCL
pub const MAP_NORESERVE: c_int = 0;

pub fn gettid() -> u32 {
    unsafe { pthread_getthreadid_np() as u32 }
}

#[cfg(target_arch = "x86_64")]
pub unsafe fn set_gs(pointer: usize) {
    amd64_set_gsbase(pointer as *mut c_void);
}

// FreeBSD's struct _umtx_time layout on amd64 and arm64.
#[repr(C)]
struct UmtxTime {
    seconds: i64,
    nanoseconds: i64,
    flags: u32,
    clock: u32,
}

pub unsafe fn futex_wait(address: usize, value: u32, ms: u32) -> bool {
    const WAIT_UINT_PRIVATE: c_int = 15;
    const CLOCK_MONOTONIC: u32 = 4;
    const ETIMEDOUT: i32 = 60;
    let time = UmtxTime {
        seconds: (ms / 1000) as i64,
        nanoseconds: (ms % 1000) as i64 * 1_000_000,
        flags: 0,
        clock: CLOCK_MONOTONIC,
    };
    let (size, timeout) = if ms == u32::MAX {
        (0, std::ptr::null())
    } else {
        (std::mem::size_of::<UmtxTime>(), &raw const time)
    };
    let result = _umtx_op(
        address as *mut c_void,
        WAIT_UINT_PRIVATE,
        value.into(),
        size,
        timeout,
    );
    result >= 0 || std::io::Error::last_os_error().raw_os_error() != Some(ETIMEDOUT)
}

pub unsafe fn futex_wake(address: usize, count: i32) {
    const WAKE_PRIVATE: c_int = 16;
    _umtx_op(
        address as *mut c_void,
        WAKE_PRIVATE,
        count as c_ulong,
        0,
        std::ptr::null(),
    );
}

pub unsafe fn wait_until(address: usize, value: u32, deadline: Option<u64>, shared: bool) -> bool {
    const WAIT_UINT: c_int = 11;
    const WAIT_UINT_PRIVATE: c_int = 15;
    const UMTX_ABSTIME: u32 = 1;
    const CLOCK_MONOTONIC: u32 = 4;
    const ETIMEDOUT: i32 = 60;
    let time = deadline.map(|ns| UmtxTime {
        seconds: (ns / 1_000_000_000) as i64,
        nanoseconds: (ns % 1_000_000_000) as i64,
        flags: UMTX_ABSTIME,
        clock: CLOCK_MONOTONIC,
    });
    let (size, timeout) = time.as_ref().map_or((0, std::ptr::null()), |t| {
        (std::mem::size_of::<UmtxTime>(), t)
    });
    let operation = if shared { WAIT_UINT } else { WAIT_UINT_PRIVATE };
    let result = _umtx_op(
        address as *mut c_void,
        operation,
        value.into(),
        size,
        timeout,
    );
    result >= 0 || std::io::Error::last_os_error().raw_os_error() != Some(ETIMEDOUT)
}

pub unsafe fn wake_waiters(address: usize, count: i32, shared: bool) -> isize {
    const WAKE: c_int = 3;
    const WAKE_PRIVATE: c_int = 16;
    let operation = if shared { WAKE } else { WAKE_PRIVATE };
    let result = _umtx_op(
        address as *mut c_void,
        operation,
        count as c_ulong,
        0,
        std::ptr::null(),
    );
    // Unlike Linux, UMTX_OP_WAKE does not return the number of woken threads.
    if result == 0 {
        1
    } else {
        -1
    }
}
