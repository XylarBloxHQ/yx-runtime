use super::Event;
use std::ffi::c_int;
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

#[repr(C)]
struct Watched {
    file: c_int,
    wanted: i16,
    seen: i16,
}

extern "C" {
    fn epoll_create1(flags: c_int) -> c_int;
    fn epoll_ctl(queue: c_int, op: c_int, fd: c_int, event: *const Event) -> c_int;
    fn epoll_wait(queue: c_int, events: *mut Event, room: c_int, ms: c_int) -> c_int;
    fn ppoll(files: *mut Watched, count: usize, time: *const [i64; 2], signals: usize) -> c_int;
    fn syscall(n: std::ffi::c_long, ...) -> std::ffi::c_long;
}

const ADD: c_int = 1;
const DELETE: c_int = 2;
const MODIFY: c_int = 3;

pub fn create() -> c_int {
    unsafe { epoll_create1(0x80000) }
}

pub fn update(queue: c_int, fd: c_int, event: Event) -> c_int {
    unsafe {
        // Most registrations are new. Try a modification only for an existing watch.
        let result = epoll_ctl(queue, ADD, fd, &event);
        if result == 0 || std::io::Error::last_os_error().raw_os_error() != Some(17) {
            result
        } else {
            epoll_ctl(queue, MODIFY, fd, &event)
        }
    }
}

pub fn rearm(queue: c_int, fd: c_int, event: Event) -> c_int {
    unsafe {
        let result = epoll_ctl(queue, MODIFY, fd, &event);
        if result == 0 || std::io::Error::last_os_error().raw_os_error() != Some(2) {
            result
        } else {
            epoll_ctl(queue, ADD, fd, &event)
        }
    }
}

pub fn remove(queue: c_int, fd: c_int) -> c_int {
    unsafe { epoll_ctl(queue, DELETE, fd, std::ptr::null()) }
}

pub fn wait(queue: c_int, events: &mut [Event], left: Option<u64>) -> c_int {
    const EPOLL_PWAIT2: std::ffi::c_long = 441;
    static OLD_KERNEL: AtomicBool = AtomicBool::new(false);

    let time = left.map(|ns| [(ns / 1_000_000_000) as i64, (ns % 1_000_000_000) as i64]);
    let time = time
        .as_ref()
        .map_or(std::ptr::null(), |time| time as *const _);
    if !OLD_KERNEL.load(Relaxed) {
        let count = unsafe {
            syscall(
                EPOLL_PWAIT2,
                queue as std::ffi::c_long,
                events.as_mut_ptr(),
                events.len(),
                time,
                0usize,
                8usize,
            )
        };
        if count >= 0 || std::io::Error::last_os_error().raw_os_error() != Some(38) {
            return count as c_int;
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
        return ready;
    }
    unsafe { epoll_wait(queue, events.as_mut_ptr(), events.len() as c_int, 0) }
}
