use crate::order::*;
use std::collections::HashMap;
use std::ffi::c_int;
use std::os::fd::IntoRawFd;
use std::sync::atomic::AtomicU64;
use std::sync::{Arc, Mutex};

use super::{mach, signal};
use crate::mac::system::{fail, to_mac, uptime};
use crate::sys::{self, Event};
use crate::util::*;

mod c {
    use std::ffi::c_int;

    extern "C" {
        pub fn getsockopt(f: c_int, l: c_int, o: c_int, v: usize, n: *mut u32) -> c_int;
        pub fn waitid(k: c_int, i: u32, o: usize, f: c_int) -> c_int;
    }
}

const READ: i16 = -1;
const WRITE: i16 = -2;
const VNODE: i16 = -4;
const PROC: i16 = -5;
const SIGNAL: i16 = -6;
const TIMER: i16 = -7;
const PORT: i16 = -8;
const USER: i16 = -10;
const ADD: u16 = 1;
const DELETE: u16 = 2;
const ENABLE: u16 = 4;
const DISABLE: u16 = 8;
const ONESHOT: u16 = 0x10;
const CLEAR: u16 = 0x20;
const RECEIPT: u16 = 0x40;
const DISPATCH: u16 = 0x80;
const EOF: u16 = 0x8000;
const ERROR: u16 = 0x4000;

#[derive(Clone, Copy, Default)]
struct Kev {
    ident: u64,
    filter: i16,
    flags: u16,
    fflags: u32,
    data: i64,
    udata: u64,
    ext: [u64; 2],
}

struct Note {
    event: Kev,
    id: u64,
    fd: i32,
    on: bool,
    always: bool,
}

#[derive(Default)]
struct KernelQueue {
    notes: Vec<Note>,
    next: u64,
}

static KQS: Mutex<Option<HashMap<i32, Arc<Mutex<KernelQueue>>>>> = Mutex::new(None);

static QUEUE: Marks = [const { AtomicU64::new(0) }; 1024];
static WATCHED: Marks = [const { AtomicU64::new(0) }; 1024];

type Marks = [AtomicU64; 1024];

fn mark(marks: &Marks, f: i32) {
    if let Some(m) = marks.get(f as usize / 64) {
        m.fetch_or(1 << (f as usize % 64), SeqCst);
    }
}

fn unmark(marks: &Marks, f: i32) -> bool {
    let b = 1 << (f as usize % 64);
    marks
        .get(f as usize / 64)
        .is_none_or(|m| m.load(Relaxed) & b != 0 && m.fetch_and(!b, SeqCst) & b != 0)
}

pub fn closed(f: i32) {
    if f < 0 {
        return;
    }
    if unmark(&QUEUE, f) {
        let queues = KQS.lock().unwrap().get_or_insert_default().remove(&f);
        if let Some(queue) = queues {
            for n in queue.lock().unwrap().notes.drain(..) {
                drop_note(&n);
            }
        }
    }
    if unmark(&WATCHED, f) {
        let queues: Vec<_> = KQS
            .lock()
            .unwrap()
            .get_or_insert_default()
            .iter()
            .map(|(e, q)| (*e, q.clone()))
            .collect();
        for (ep, queue) in queues {
            let mut g = queue.lock().unwrap();
            while let Some(i) = g.notes.iter().position(|n| {
                n.event.ident == f as u64 && matches!(n.event.filter, READ | WRITE | VNODE)
            }) {
                unsafe {
                    g.remove(ep, i);
                }
            }
        }
    }
}

fn drop_note(note: &Note) {
    if note.event.filter == SIGNAL {
        signal::unwatch(note.event.ident as i32, note.fd);
    }
    if note.fd >= 0 {
        unsafe {
            sys::close(note.fd);
        }
    }
}

fn own(n: &Note) -> bool {
    !matches!(n.event.filter, READ | WRITE)
}

impl KernelQueue {
    unsafe fn arm(&mut self, ep: i32, fd: i32) -> i32 {
        let (mut want, mut clear) = (0u32, true);
        for note in self
            .notes
            .iter()
            .filter(|n| !own(n) && n.event.ident == fd as u64 && n.on && !n.always)
        {
            want |= if note.event.filter == READ {
                sys::CAN_READ | sys::NOBODY_WRITES
            } else {
                sys::CAN_WRITE
            };
            clear &= note.event.flags & CLEAR != 0;
        }
        if want == 0 {
            sys::unwatch(ep, fd);
            return 0;
        }
        let event = Event {
            what: want | if clear { sys::PER_CHANGE } else { 0 },
            id: fd as u64,
        };
        sys::watch(ep, fd, event)
    }

    unsafe fn arm_own(&self, ep: i32, i: usize) -> i32 {
        let note = &self.notes[i];
        let event = Event {
            what: if note.on { sys::CAN_READ } else { 0 },
            id: 1 << 63 | note.id,
        };
        sys::watch(ep, note.fd, event)
    }

    unsafe fn remove(&mut self, ep: i32, i: usize) {
        let notes = self.notes.swap_remove(i);
        if own(&notes) {
            if notes.fd >= 0 {
                sys::unwatch(ep, notes.fd);
            }
            drop_note(&notes);
        } else {
            self.arm(ep, notes.event.ident as i32);
        }
    }

    unsafe fn change(&mut self, ep: i32, event: &Kev) -> i32 {
        let at = self.notes.iter().position(|note| {
            note.event.ident == event.ident
                && note.event.filter == event.filter
                && (event.flags & 0x100 == 0 || note.event.udata == event.udata)
        });
        if event.flags & DELETE != 0 {
            return match at {
                None => 2,
                Some(i) => {
                    self.remove(ep, i);
                    0
                }
            };
        }
        if at.is_none() && event.flags & ADD == 0 {
            return 2;
        }
        let new = at.is_none();
        let i = at.unwrap_or_else(|| {
            self.next += 1;
            self.notes.push(Note {
                event: *event,
                id: self.next,
                fd: -1,
                on: true,
                always: false,
            });
            self.notes.len() - 1
        });
        {
            let note = &mut self.notes[i];
            if event.flags & DISABLE != 0 {
                note.on = false;
            } else if event.flags & (ENABLE | ADD) != 0 {
                note.on = true;
            }
            if event.flags & ADD != 0 || event.filter != USER {
                let f = if event.flags & ADD != 0 {
                    event.flags
                } else {
                    note.event.flags
                };
                let keep = note.event;
                note.event = Kev {
                    flags: f,
                    fflags: if event.filter == USER {
                        keep.fflags
                    } else {
                        event.fflags
                    },
                    ..*event
                };
                if event.flags & ADD == 0 {
                    note.event.data = keep.data;
                    note.event.fflags = keep.fflags;
                }
            }
        }
        if new && matches!(event.filter, READ | WRITE | VNODE) {
            mark(&WATCHED, event.ident as i32);
        }
        let error = match event.filter {
            READ | WRITE => {
                let e = self.arm(ep, event.ident as i32);
                if e == 1 {
                    self.notes[i].always = true;
                    0
                } else {
                    e
                }
            }
            _ => {
                if new {
                    let id = event.ident as i32;
                    let f = match event.filter {
                        TIMER => sys::new_timer(event.fflags & 8 != 0),
                        USER => sys::new_bell(),
                        PROC => match sys::file_for_the_end_of(id) {
                            Ok(file) => file.into_raw_fd(),
                            Err(error) => {
                                self.notes.pop();
                                return to_mac(error);
                            }
                        },
                        PORT => mach::event(event.ident as u32),
                        SIGNAL => {
                            let f = sys::new_bell();
                            signal::watch(id, f);
                            f
                        }
                        VNODE => match sys::file_for_changes_of(id, event.fflags) {
                            Ok(file) => file.into_raw_fd(),
                            Err(error) => {
                                self.notes.pop();
                                return to_mac(error);
                            }
                        },
                        _ => {
                            crate::placeholder!(
                                "kqueue filter {} is not written yet",
                                event.filter
                            );
                            self.notes.pop();
                            return 22;
                        }
                    };
                    if f < 0 {
                        let e = sys::errno();
                        self.notes.pop();
                        return if event.filter == PORT { 45 } else { to_mac(e) };
                    }
                    self.notes[i].fd = f;
                }
                let f = self.notes[i].fd;
                if event.filter == TIMER && event.flags & ADD != 0 {
                    let unit = if event.fflags & 1 != 0 {
                        1_000_000_000
                    } else if event.fflags & 2 != 0 {
                        1000
                    } else if event.fflags & 4 != 0 {
                        1
                    } else {
                        1_000_000
                    };
                    let ns = (event.data.max(0) as u64).saturating_mul(unit).max(1);
                    let abs = event.fflags & 8 != 0;
                    let once = abs || event.flags & ONESHOT != 0;
                    sys::set_timer(f, abs, ns, if once { 0 } else { ns });
                }
                if event.filter == USER {
                    let note = &mut self.notes[i];
                    let value = event.fflags & 0xff_ffff;
                    note.event.fflags = match event.fflags >> 30 {
                        1 => note.event.fflags & value,
                        2 => note.event.fflags | value,
                        3 => value,
                        _ if new => value,
                        _ => note.event.fflags,
                    };
                    if event.flags & ADD != 0 || event.udata != 0 {
                        note.event.udata = event.udata;
                    }
                    if event.fflags & 0x100_0000 != 0 {
                        sys::write(f, &1u64 as *const u64 as *const _, 8);
                    }
                }
                self.arm_own(ep, i)
            }
        };
        if error != 0 && new {
            let n = self.notes.pop().unwrap();
            drop_note(&n);
        }
        if error == 0 {
            0
        } else {
            to_mac(error)
        }
    }

    unsafe fn tell(&mut self, ep: i32, i: usize, what: u32) -> Option<Kev> {
        let note = &mut self.notes[i];
        if !note.on {
            return None;
        }
        let mut event = Kev {
            flags: note.event.flags & !(ENABLE | DISABLE | RECEIPT),
            data: 0,
            fflags: 0,
            ..note.event
        };
        let id = note.event.ident as i32;
        let error = || to_mac(sys::socket_option(id, sys::ERROR_OF_THE_SOCKET)) as u32;
        match note.event.filter {
            READ => {
                event.data = if note.always {
                    let file = std::mem::ManuallyDrop::new(
                        <std::fs::File as std::os::fd::FromRawFd>::from_raw_fd(id),
                    );
                    let size = file.metadata().map_or(0, |m| m.len() as i64);
                    size - sys::lseek(id, 0, 1) as i64
                } else if sys::socket_option(id, sys::IS_LISTENING) != 0 {
                    1
                } else {
                    sys::bytes_to_read(id) as i64
                };
                if note.always && event.data <= 0 {
                    return None;
                }
                if what & (sys::NOBODY_WRITES | sys::HAS_ENDED | sys::HAS_FAILED) != 0 {
                    event.flags |= EOF;
                    if what & sys::HAS_FAILED != 0 {
                        event.fflags = error();
                    }
                }
            }
            WRITE => {
                event.data = if note.always {
                    1 << 30
                } else {
                    (sys::socket_option(id, sys::SEND_BUFFER) - sys::bytes_not_sent(id)).max(1)
                        as i64
                };
                if what & (sys::HAS_ENDED | sys::HAS_FAILED) != 0 {
                    event.flags |= EOF;
                    if what & sys::HAS_FAILED != 0 {
                        event.fflags = error();
                    }
                }
            }
            TIMER => {
                let mut pointer = 0u64;
                if sys::read(note.fd, &mut pointer as *mut u64 as *mut _, 8) != 8 {
                    return None;
                }
                event.data = pointer as i64;
            }
            USER => {
                event.fflags = note.event.fflags;
                if note.event.flags & (CLEAR | DISPATCH | ONESHOT) != 0 {
                    let mut pointer = 0u64;
                    if sys::read(note.fd, &mut pointer as *mut u64 as *mut _, 8) != 8 {
                        return None;
                    }
                    note.event.fflags = 0;
                }
            }
            SIGNAL => {
                let mut pointer = 0u64;
                if sys::read(note.fd, &mut pointer as *mut u64 as *mut _, 8) != 8 {
                    return None;
                }
                event.data = pointer as i64;
            }
            PROC => {
                const BY_PROCESS_NUMBER: c_int = 1;
                const HAS_ENDED: c_int = 4;
                const DO_NOT_WAIT: c_int = 1;
                const LEAVE_IT_FOR_THE_PROGRAM: c_int = 0x0100_0000;
                let mut s = [0i32; 32];
                c::waitid(
                    BY_PROCESS_NUMBER,
                    note.event.ident as u32,
                    s.as_mut_ptr() as usize,
                    HAS_ENDED | DO_NOT_WAIT | LEAVE_IT_FOR_THE_PROGRAM,
                );
                event.fflags = note.event.fflags & 0x8400_0000;
                event.flags |= EOF | ONESHOT;
                note.event.flags |= ONESHOT;
                if note.event.fflags & 0x0400_0000 != 0 {
                    event.data = if s[2] == 1 {
                        (s[6] & 0xff) << 8
                    } else {
                        signal::from_linux(s[6])
                    } as i64;
                }
            }
            VNODE => {
                event.fflags = sys::changes_in(note.fd) & note.event.fflags;
                if event.fflags == 0 {
                    return None;
                }
            }
            _ => event.data = mach::waiting_port(note.event.ident as u32)? as i64,
        }
        if note.event.flags & ONESHOT != 0 {
            self.remove(ep, i);
        } else if note.event.flags & DISPATCH != 0 {
            note.on = false;
            if own(&self.notes[i]) {
                self.arm_own(ep, i);
            } else {
                self.arm(ep, id);
            }
        }
        Some(event)
    }
}

unsafe fn run(
    ep: i32,
    ch: usize,
    count: i32,
    ev: usize,
    m: i32,
    big: bool,
    t: *const [i64; 2],
) -> i32 {
    let queue = match KQS.lock().unwrap().get_or_insert_default().get(&ep) {
        Some(q) => q.clone(),
        None => return fail(9),
    };
    let step = if big { 48 } else { 32 };
    let m = m.max(0) as usize;
    let mut got = 0;
    let get = |i: usize| {
        let p = ch + i * step;
        Kev {
            ident: read_at(p),
            filter: read_at(p + 8),
            flags: read_at(p + 10),
            fflags: read_at(p + 12),
            data: read_at(p + 16),
            udata: read_at(p + 24),
            ext: if big { read_at(p + 32) } else { [0; 2] },
        }
    };
    let put = |i: usize, event: &Kev| {
        let p = ev + i * step;
        write_at(p, event.ident);
        write_at(p + 8, event.filter);
        write_at(p + 10, event.flags);
        write_at(p + 12, event.fflags);
        write_at(p + 16, event.data);
        write_at(p + 24, event.udata);
        if big {
            write_at(p + 32, event.ext);
        }
    };
    if count > 0 {
        let mut g = queue.lock().unwrap();
        for i in 0..count as usize {
            let event = get(i);
            let error = g.change(ep, &event);
            if error != 0 || event.flags & RECEIPT != 0 {
                if got < m {
                    put(
                        got,
                        &Kev {
                            flags: event.flags | ERROR,
                            data: error as i64,
                            ..event
                        },
                    );
                    got += 1;
                } else if error != 0 {
                    return fail(error);
                }
            }
        }
    }
    if got > 0 || m == 0 {
        return got as i32;
    }
    let end = t.as_ref().map(|t| {
        uptime()
            .saturating_add((t[0].max(0) as u64).saturating_mul(1_000_000_000))
            .saturating_add(t[1].max(0) as u64)
    });
    let mut first = true;
    loop {
        {
            let mut g = queue.lock().unwrap();
            let mut i = 0;
            while i < g.notes.len() && got < m {
                let notes = g.notes.len();
                if g.notes[i].always {
                    if let Some(k) = g.tell(ep, i, 0) {
                        put(got, &k);
                        got += 1;
                    }
                }
                if g.notes.len() == notes {
                    i += 1;
                }
            }
        }
        let left = if got > 0 {
            Some(0)
        } else {
            end.map(|e| e.saturating_sub(uptime()))
        };
        if left == Some(0) && !first && got == 0 {
            return 0;
        }
        first = false;
        let mut events = [Event::default(); 64];
        let room = (m - got).clamp(1, 64);
        let result = sys::wait_for_events(ep, &mut events[..room], left);
        if result < 0 {
            return if got > 0 { got as i32 } else { -1 };
        }
        let mut g = queue.lock().unwrap();
        for event in &events[..result as usize] {
            let (id, what) = (event.id, event.what);
            if id >> 63 != 0 {
                if let Some(i) = g
                    .notes
                    .iter()
                    .position(|n| own(n) && n.id == id & !(1 << 63))
                {
                    if got < m {
                        if let Some(k) = g.tell(ep, i, what) {
                            put(got, &k);
                            got += 1;
                        }
                    }
                }
                continue;
            }
            let ended = sys::HAS_ENDED | sys::HAS_FAILED;
            for (f, bits) in [
                (READ, sys::CAN_READ | sys::NOBODY_WRITES | ended),
                (WRITE, sys::CAN_WRITE | ended),
            ] {
                if what & bits != 0 && got < m {
                    if let Some(i) = g
                        .notes
                        .iter()
                        .position(|n| n.event.filter == f && n.event.ident == id)
                    {
                        if let Some(k) = g.tell(ep, i, what) {
                            put(got, &k);
                            got += 1;
                        }
                    }
                }
            }
        }
        if got > 0 {
            return got as i32;
        }
    }
}

crate::apis_c! {
    fn kqueue() -> c_int {
        let f = sys::new_queue();
        if f >= 0 {
            mark(&QUEUE, f);
            KQS.lock()
                .unwrap()
                .get_or_insert_default()
                .insert(f, Default::default());
        }
        f
    }

    fn kevent(q: c_int, ch: usize, n: c_int, ev: usize, m: c_int, t: *const [i64; 2]) -> c_int {
        run(q, ch, n, ev, m, false, t)
    }

    fn kevent64(
        q: c_int,
        ch: usize,
        n: c_int,
        ev: usize,
        m: c_int,
        f: u32,
        t: *const [i64; 2],
    ) -> c_int {
        let now = [0i64; 2];
        run(q, ch, n, ev, m, true, if f & 1 != 0 { &now } else { t })
    }
}
