use super::{Event, EDGE, ERROR, HANGUP, ONCE, READ, READ_END, WRITE};
use std::ffi::c_int;
use std::mem::MaybeUninit;
use std::ptr::{null, null_mut};

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Kevent {
    ident: usize,
    filter: i16,
    flags: u16,
    fflags: u32,
    data: i64,
    udata: usize,
    ext: [u64; 4],
}

extern "C" {
    fn kqueuex(flags: u32) -> c_int;
    fn kevent(
        queue: c_int,
        changes: *const Kevent,
        nchanges: c_int,
        events: *mut Kevent,
        nevents: c_int,
        time: *const [i64; 2],
    ) -> c_int;
    fn __error() -> *mut c_int;
}

const EVFILT_READ: i16 = -1;
const EVFILT_WRITE: i16 = -2;
const EVFILT_PROC: i16 = -5;
const EV_ADD: u16 = 1;
const EV_DELETE: u16 = 2;
const EV_ENABLE: u16 = 4;
const EV_ONESHOT: u16 = 0x10;
const EV_CLEAR: u16 = 0x20;
const EV_RECEIPT: u16 = 0x40;
const EV_DISPATCH: u16 = 0x80;
const EV_ERROR: u16 = 0x4000;
const EV_EOF: u16 = 0x8000;
const NOTE_EXIT: u32 = 0x80000000;
const ENOENT: c_int = 2;
const NOTE_LOWAT: u32 = 1;

pub fn create() -> c_int {
    const KQUEUE_CLOEXEC: u32 = 1;
    unsafe { kqueuex(KQUEUE_CLOEXEC) }
}

pub fn watch_process(queue: c_int, pid: i32) -> c_int {
    let change = Kevent {
        ident: pid as usize,
        filter: EVFILT_PROC,
        flags: EV_ADD | EV_ONESHOT,
        fflags: NOTE_EXIT,
        ..Default::default()
    };
    unsafe { kevent(queue, &change, 1, null_mut(), 0, null()) }
}

fn change(queue: c_int, fd: c_int, event: Option<Event>) -> c_int {
    let changes = [(EVFILT_READ, READ | READ_END), (EVFILT_WRITE, WRITE)].map(|(filter, bits)| {
        let mut entry = Kevent {
            ident: fd as usize,
            filter,
            flags: EV_DELETE | EV_RECEIPT,
            ..Default::default()
        };
        if let Some(event) = event {
            let hangup_only = filter == EVFILT_READ && event.what & (READ | READ_END | WRITE) == 0;
            if event.what & bits != 0 || hangup_only {
                entry.flags = EV_ADD | EV_ENABLE | EV_RECEIPT;
                if event.what & EDGE != 0 || hangup_only {
                    entry.flags |= EV_CLEAR;
                }
                if event.what & ONCE != 0 {
                    entry.flags |= EV_DISPATCH;
                }
                entry.udata = event.id as usize;
                // The filter's data field is kernel-owned. Keep the hangup-only marker
                // in the read low-water limit via NOTE_LOWAT.
                if hangup_only {
                    entry.fflags = NOTE_LOWAT;
                    entry.data = i32::MAX as i64;
                }
            }
        }
        entry
    });
    let mut receipts = [MaybeUninit::<Kevent>::uninit(); 2];
    let count = unsafe {
        kevent(
            queue,
            changes.as_ptr(),
            2,
            receipts.as_mut_ptr().cast(),
            2,
            null(),
        )
    };
    if count < 0 {
        return -1;
    }
    for (request, receipt) in changes.iter().zip(&receipts[..count as usize]) {
        let error = unsafe { receipt.assume_init_ref() }.data as c_int;
        if error != 0 && !(error == ENOENT && request.flags & EV_DELETE != 0) {
            unsafe { *__error() = error };
            return -1;
        }
    }
    0
}

pub fn update(queue: c_int, fd: c_int, event: Event) -> c_int {
    change(queue, fd, Some(event))
}

pub use update as rearm;

pub fn remove(queue: c_int, fd: c_int) -> c_int {
    change(queue, fd, None)
}

pub fn wait(queue: c_int, events: &mut [Event], left: Option<u64>) -> c_int {
    let mut native = [MaybeUninit::<Kevent>::uninit(); 64];
    let room = events.len().min(native.len());
    if room == 0 {
        return 0;
    }
    let time = left.map(|ns| [(ns / 1_000_000_000) as i64, (ns % 1_000_000_000) as i64]);
    let time = time.as_ref().map_or(null(), |time| time as *const _);
    let count = unsafe {
        kevent(
            queue,
            null(),
            0,
            native.as_mut_ptr().cast(),
            room as c_int,
            time,
        )
    };
    if count <= 0 {
        return count;
    }
    for (native, event) in native[..count as usize].iter().zip(events) {
        let native = unsafe { native.assume_init_ref() };
        let mut what = match native.filter {
            EVFILT_READ => READ,
            EVFILT_WRITE => WRITE,
            _ => 0,
        };
        if native.flags & EV_EOF != 0 {
            what |= HANGUP;
            if native.filter == EVFILT_READ {
                what |= READ_END;
            }
        }
        if native.flags & EV_ERROR != 0 || native.flags & EV_EOF != 0 && native.fflags != 0 {
            what |= ERROR;
        }
        *event = Event {
            id: native.udata as u64,
            what,
        };
    }
    count
}
