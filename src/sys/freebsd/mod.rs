use std::ffi::{c_char, c_int, c_long, c_ulong, c_void, CString};
use std::os::fd::{FromRawFd, OwnedFd};
use std::os::unix::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::AtomicU32;

use super::{errno, getpid, getsockopt, numbers_in, read_through_pipe};
use super::{seconds_and_nanoseconds, setsockopt, Limit};
use crate::order::*;

mod facts;
pub use facts::*;

extern "C" {
    fn pthread_getthreadid_np() -> c_int;
    fn pthread_main_np() -> c_int;
    #[cfg(target_arch = "x86_64")]
    fn amd64_set_gsbase(address: usize) -> c_int;
    fn thr_kill(thread: c_long, signal: c_int) -> c_int;
    fn kqueue1(flags: c_int) -> c_int;
    fn kevent(
        queue: c_int,
        changes: *const Change,
        change_count: c_int,
        events: *mut Change,
        room: c_int,
        time: *const [i64; 2],
    ) -> c_int;
    fn _umtx_op(address: usize, what: c_int, value: c_ulong, size: usize, time: usize) -> c_int;
    fn fcntl(file: c_int, what: c_int, ...) -> c_int;
    fn sysctl(
        name: *const c_int,
        count: u32,
        old: *mut c_void,
        old_size: *mut usize,
        new: *const c_void,
        new_size: usize,
    ) -> c_int;
    fn sysctlbyname(
        name: *const c_char,
        old: *mut c_void,
        old_size: *mut usize,
        new: *const c_void,
        new_size: usize,
    ) -> c_int;
}

#[repr(C)]
pub struct SigAction {
    pub handler: usize,
    pub flags: c_int,
    mask: [u32; 4],
}

impl SigAction {
    pub fn new(handler: usize, blocked: u64, flags: c_int) -> SigAction {
        SigAction {
            handler,
            flags,
            mask: [blocked as u32, (blocked >> 32) as u32, 0, 0],
        }
    }
}

#[repr(C)]
pub struct MsgHdr {
    pub name: usize,
    pub namelen: u32,
    pub iov: *const [usize; 2],
    pub iovlen: c_int,
    pub ctl: *mut c_void,
    pub ctllen: u32,
    pub flags: c_int,
}

#[repr(C)]
pub struct StackT {
    pub sp: *mut c_void,
    pub size: usize,
    pub flags: c_int,
}

#[derive(Clone, Copy, Default)]
pub struct Event {
    pub what: u32,
    pub id: u64,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Change {
    file: usize,
    filter: i16,
    flags: u16,
    notes: u32,
    data: i64,
    id: u64,
    more: [u64; 4],
}

const READ: i16 = -1;
const WRITE: i16 = -2;
const PROCESS: i16 = -5;

const ADD: u16 = 1;
const DELETE: u16 = 2;
const ENABLE: u16 = 4;
const CLEAR: u16 = 0x20;
const RECEIPT: u16 = 0x40;
const DISPATCH: u16 = 0x80;
const ENDED: u16 = 0x8000;

pub const MAP_PRIVATE_ANON: c_int = 0x1002;
pub const MAP_NORESERVE: c_int = 0;
pub const MAP_FIXED_NOREPLACE: c_int = 0x4010;

pub const CLOSE_ON_START: c_int = 0x10_0000;
pub const NEVER_WAIT: c_int = 4;
pub const TIME_OF_DAY: c_int = 0;
pub const STEADY_TIME: c_int = 4;
pub(super) const COUNT_TO_READ: c_ulong = 0x4004_667f;
pub(super) const COUNT_NOT_SENT: c_ulong = 0x4004_6677;

pub const SOCKET: c_int = 0xffff;
pub const ERROR_OF_THE_SOCKET: c_int = 0x1007;
pub const SEND_BUFFER: c_int = 0x1001;
const RECEIVE_BUFFER: c_int = 0x1002;
pub const IS_LISTENING: c_int = 2;
pub const SOCKET_CLOSES_ON_START: c_int = 0x1000_0000;
pub const SOCKET_NEVER_WAITS: c_int = 0x2000_0000;
pub const WITHOUT_A_SIGNAL: c_int = 0x2_0000;
pub const WITHOUT_WAITING: c_int = 0x80;
pub const FILES_CLOSE_ON_START: c_int = 0x4_0000;
pub(super) const FILES_OR_PEOPLE: c_int = 0xffff;
pub(super) const FILES: c_int = 1;
pub(super) const PEOPLE: c_int = 8;

pub const TRY_AGAIN: i32 = 35;
pub const TIME_IS_UP: i32 = 60;
pub const ADDRESS_TAKEN: i32 = 48;
pub const NOBODY_LISTENS: i32 = 61;
pub const RESET: i32 = 54;
pub const NOT_CONNECTED: i32 = 57;
pub const NO_SUCH_ATTRIBUTE: i32 = 87;
pub const NOT_KNOWN: i32 = 78;
const NO_SUCH_THING: i32 = 2;

pub const LIBRARIES: [&str; 5] = [
    "libthr.so.3",
    "libc.so.7",
    "libm.so.5",
    "libgcc_s.so.1",
    "libutil.so.9",
];

pub const FREE_SIGNAL: c_int = 79;
pub const SIGNAL_WITH_FACTS: c_int = 0x43;

pub fn gettid() -> u32 {
    unsafe { pthread_getthreadid_np() as u32 }
}

pub fn is_main_thread(thread: u32) -> bool {
    static MAIN: AtomicU32 = AtomicU32::new(0);
    let known = MAIN.load(Relaxed);
    if known != 0 {
        return known == thread;
    }
    let is_main = unsafe { pthread_main_np() == 1 };
    if is_main {
        MAIN.store(thread, Relaxed);
    }
    is_main
}

#[cfg(target_arch = "x86_64")]
pub unsafe fn set_gs(p: usize) {
    amd64_set_gsbase(p);
}

pub unsafe fn signal_thread(thread: u32, signal: c_int) -> bool {
    thr_kill(thread as c_long, signal) == 0
}

pub fn new_queue() -> c_int {
    unsafe { kqueue1(CLOSE_ON_START) }
}

fn change(queue: c_int, change: Change) -> i32 {
    let mut answer = Change::default();
    let change = Change {
        flags: change.flags | RECEIPT,
        ..change
    };
    match unsafe { kevent(queue, &change, 1, &mut answer, 1, std::ptr::null()) } {
        1.. => answer.data as i32,
        _ => errno(),
    }
}

pub fn watch(queue: c_int, file: c_int, event: Event) -> i32 {
    let how = |flag: u32, own: u16| if event.what & flag != 0 { own } else { 0 };
    let kind = how(super::PER_CHANGE, CLEAR) | how(super::ONE_TIME, DISPATCH);
    let change = |filter: i16, flags: u16| Change {
        file: file as usize,
        filter,
        flags: flags | RECEIPT,
        id: event.id,
        ..Change::default()
    };
    let (mut changes, mut count) = ([Change::default(); 4], 0);
    for (filter, flag) in [(READ, super::CAN_READ), (WRITE, super::CAN_WRITE)] {
        changes[count] = change(filter, DELETE);
        count += 1;
        if event.what & flag != 0 {
            changes[count] = change(filter, ADD | ENABLE | kind);
            count += 1;
        }
    }
    let mut answers = changes;
    let (from, to, room) = (changes.as_ptr(), answers.as_mut_ptr(), count as c_int);
    let answered = unsafe { kevent(queue, from, room, to, room, std::ptr::null()) };
    if answered < 0 {
        return errno();
    }
    answers[..answered as usize]
        .iter()
        .zip(&changes)
        .filter(|(_, change)| change.flags & ADD != 0)
        .map(|(answer, _)| answer.data as i32)
        .find(|error| *error != 0)
        .unwrap_or(0)
}

pub fn unwatch(queue: c_int, file: c_int) {
    watch(queue, file, Event::default());
}

pub fn wait_for_events(queue: c_int, events: &mut [Event], left: Option<u64>) -> i64 {
    const MOST: usize = 64;
    let mut seen = [Change::default(); MOST];
    let time = left.map(seconds_and_nanoseconds);
    let time = time
        .as_ref()
        .map_or(std::ptr::null(), |time| time as *const [i64; 2]);
    let room = events.len().min(MOST) as c_int;
    let count = unsafe { kevent(queue, std::ptr::null(), 0, seen.as_mut_ptr(), room, time) };
    for (event, seen) in events.iter_mut().zip(&seen[..count.max(0) as usize]) {
        let (can, over) = match seen.filter {
            WRITE => (super::CAN_WRITE, super::HAS_ENDED),
            _ => (super::CAN_READ, super::NOBODY_WRITES),
        };
        let ended = seen.flags & ENDED != 0;
        let failed = ended && seen.notes != 0;
        *event = Event {
            what: can | if ended { over } else { 0 } | if failed { super::HAS_FAILED } else { 0 },
            id: seen.id,
        };
    }
    count as i64
}

pub fn file_for_the_end_of(process: i32) -> Result<OwnedFd, i32> {
    const AT_ITS_END: u32 = 0x8000_0000;
    let queue = new_queue();
    if queue < 0 {
        return Err(errno());
    }
    let queue_file = unsafe { OwnedFd::from_raw_fd(queue) };
    let result = change(
        queue,
        Change {
            file: process as usize,
            filter: PROCESS,
            flags: ADD,
            notes: AT_ITS_END,
            ..Change::default()
        },
    );
    match result {
        0 => Ok(queue_file),
        error => Err(error),
    }
}

pub fn file_for_changes_of(file: c_int, what: u32) -> Result<OwnedFd, i32> {
    const CHANGES_OF_A_FILE: i16 = -4;
    let queue = new_queue();
    if queue < 0 {
        return Err(errno());
    }
    let queue_file = unsafe { OwnedFd::from_raw_fd(queue) };
    let result = change(
        queue,
        Change {
            file: file as usize,
            filter: CHANGES_OF_A_FILE,
            flags: ADD | CLEAR,
            notes: what,
            ..Change::default()
        },
    );
    match result {
        0 => Ok(queue_file),
        error => Err(error),
    }
}

pub fn changes_in(queue: c_int) -> u32 {
    let mut seen = Change::default();
    let now = [0; 2];
    match unsafe { kevent(queue, std::ptr::null(), 0, &mut seen, 1, &now) } {
        1 => seen.notes,
        _ => 0,
    }
}

pub fn facts(name: &[c_int]) -> Option<Vec<u8>> {
    let mut size = 0;
    let ask = |to: *mut c_void, size: &mut usize| unsafe {
        let count = name.len() as u32;
        sysctl(name.as_ptr(), count, to, size, std::ptr::null(), 0) == 0
    };
    if !ask(std::ptr::null_mut(), &mut size) {
        return None;
    }
    size += size / 4 + 64;
    let mut bytes = vec![0u8; size];
    ask(bytes.as_mut_ptr() as *mut c_void, &mut size).then(|| {
        bytes.truncate(size);
        bytes
    })
}

fn added_later(name: &str) -> Option<usize> {
    Some(crate::mac::native(name)).filter(|function| *function != 0)
}

pub fn new_folder_watch() -> c_int {
    match added_later("inotify_init1") {
        Some(start) => unsafe {
            crate::library::c!(start, (c_int) -> c_int, CLOSE_ON_START | NEVER_WAIT)
        },
        None => -1,
    }
}

pub unsafe fn watch_folder(watch: c_int, path: *const c_char, what: u32) -> c_int {
    match added_later("inotify_add_watch") {
        Some(add) => {
            crate::library::c!(add, (c_int, *const c_char, u32) -> c_int, watch, path, what)
        }
        None => -1,
    }
}

pub unsafe fn unwatch_folder(watch: c_int, folder: c_int) -> c_int {
    match added_later("inotify_rm_watch") {
        Some(remove) => crate::library::c!(remove, (c_int, c_int) -> c_int, watch, folder),
        None => -1,
    }
}

fn numbers_of(name: &str) -> Option<Vec<c_int>> {
    extern "C" {
        fn sysctlnametomib(name: *const c_char, to: *mut c_int, count: *mut usize) -> c_int;
    }
    let name = CString::new(name).ok()?;
    let (mut numbers, mut count) = (vec![0; 24], 24);
    let known = unsafe { sysctlnametomib(name.as_ptr(), numbers.as_mut_ptr(), &mut count) == 0 };
    numbers.truncate(count);
    known.then_some(numbers)
}

pub fn fact(name: &str) -> Option<Vec<u8>> {
    let name = CString::new(name).ok()?;
    let mut size = 0;
    let ask = |to: *mut c_void, size: &mut usize| unsafe {
        sysctlbyname(name.as_ptr(), to, size, std::ptr::null(), 0) == 0
    };
    if !ask(std::ptr::null_mut(), &mut size) {
        return None;
    }
    let mut bytes = vec![0u8; size];
    ask(bytes.as_mut_ptr() as *mut c_void, &mut size).then(|| {
        bytes.truncate(size);
        bytes
    })
}

pub fn number(name: &str) -> Option<u64> {
    let bytes = fact(name)?;
    match bytes.len() {
        4 => Some(u32::from_ne_bytes(bytes.try_into().ok()?) as u64),
        8 => Some(u64::from_ne_bytes(bytes.try_into().ok()?)),
        _ => None,
    }
}

pub fn text(name: &str) -> Option<String> {
    Some(until_zero(&fact(name)?))
}

pub fn until_zero(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|byte| *byte == 0);
    String::from_utf8_lossy(&bytes[..end.unwrap_or(bytes.len())]).into()
}

pub fn freebsd_below() -> Option<&'static str> {
    None
}

pub fn is_running(process: i32) -> bool {
    ProcessFacts::of(process).is_some_and(|facts| facts.state() != 'Z')
}

pub fn threads() -> Vec<u32> {
    ProcessFacts::of_the_threads_of(unsafe { getpid() })
        .iter()
        .map(ProcessFacts::thread)
        .collect()
}

pub fn own_program() -> Option<PathBuf> {
    const KERNEL: c_int = 1;
    const PROCESSES: c_int = 14;
    const PATH: c_int = 12;
    const THIS: c_int = -1;
    let path = until_zero(&facts(&[KERNEL, PROCESSES, PATH, THIS])?);
    (!path.is_empty()).then(|| path.into())
}

pub fn path_of(handle: c_int) -> String {
    match name_of(handle) {
        Ok(name) => name.to_string_lossy().into(),
        Err(_) => format!("/dev/fd/{handle}"),
    }
}

pub fn name_of(handle: c_int) -> std::io::Result<PathBuf> {
    const FACTS: c_int = 22;
    const SIZE: usize = 1392;
    const PATH: usize = 368;
    let mut found = [0u32; SIZE / 4];
    found[0] = SIZE as u32;
    if unsafe { fcntl(handle, FACTS, found.as_mut_ptr()) } != 0 {
        return Err(std::io::Error::last_os_error());
    }
    let bytes: Vec<u8> = found[PATH / 4..]
        .iter()
        .flat_map(|part| part.to_ne_bytes())
        .collect();
    let path = until_zero(&bytes);
    if path.is_empty() {
        return Err(std::io::Error::from_raw_os_error(NO_SUCH_THING));
    }
    Ok(path.into())
}

pub fn open_handles() -> Vec<c_int> {
    const KERNEL: c_int = 1;
    const PROCESSES: c_int = 14;
    const FILES: c_int = 33;
    const HANDLE: usize = 8;
    let Some(bytes) = facts(&[KERNEL, PROCESSES, FILES, unsafe { getpid() }]) else {
        return numbers_in("/dev/fd");
    };
    let mut found = vec![];
    let mut rest = &bytes[..];
    while rest.len() > HANDLE + 4 {
        let number = |place: usize| i32::from_ne_bytes(rest[place..place + 4].try_into().unwrap());
        let size = number(0) as usize;
        if size <= HANDLE + 4 || size > rest.len() {
            break;
        }
        if number(HANDLE) >= 0 {
            found.push(number(HANDLE));
        }
        rest = &rest[size..];
    }
    found
}

pub unsafe fn read_carefully(from: usize, size: usize, to: usize) -> bool {
    read_through_pipe(from, size, to)
}

pub(super) unsafe fn sender_in(place: usize) -> [u32; 3] {
    let [_, process, user, _, group]: [u32; 5] = crate::util::read_at(place);
    [process, user, group]
}

pub(super) fn other_end_of(socket: c_int) -> Option<[u32; 3]> {
    const UNIX_SOCKET: c_int = 0;
    const OTHER_END: c_int = 1;
    let mut who = [0u32; 22];
    let mut size = size_of_val(&who) as u32;
    let to = &raw mut who as *mut c_void;
    let known = unsafe { getsockopt(socket, UNIX_SOCKET, OTHER_END, to, &mut size) == 0 };
    known.then_some([who[20], who[1], who[3]])
}

pub fn make_room_for_packets(socket: c_int) {
    static SIZE: c_int = 256 << 10;
    let size = &raw const SIZE as *const c_void;
    for buffer in [SEND_BUFFER, RECEIVE_BUFFER] {
        unsafe { setsockopt(socket, SOCKET, buffer, size, 4) };
    }
}

pub fn tell_who_sends(socket: c_int) {
    const UNIX_SOCKET: c_int = 0;
    const WITH_THE_SENDER_ALWAYS: c_int = 3;
    let on: c_int = 1;
    let from = &raw const on as *const c_void;
    unsafe { setsockopt(socket, UNIX_SOCKET, WITH_THE_SENDER_ALWAYS, from, 4) };
}

pub fn unix_address(path: &[u8]) -> ([u8; 110], u32) {
    let mut bytes = [0; 110];
    let count = path.len().min(104);
    let size = count as u32 + 2;
    bytes[0] = size as u8;
    bytes[1] = super::UNIX as u8;
    bytes[2..2 + count].copy_from_slice(&path[..count]);
    (bytes, size)
}

pub fn address_without_a_file(_name: &[u8]) -> std::io::Result<SocketAddr> {
    Err(std::io::ErrorKind::Unsupported.into())
}

#[repr(C)]
struct WaitTime {
    time: [i64; 2],
    flags: u32,
    clock: u32,
}

pub unsafe fn wait_at(address: usize, value: u32, limit: Option<Limit>, shared: bool) -> bool {
    const WAIT: c_int = 11;
    const WAIT_PRIVATE: c_int = 15;
    const AT_A_MOMENT: u32 = 1;
    let time = limit.map(|limit| {
        let (time, flags) = match limit {
            Limit::For(time) => (time, 0),
            Limit::Until(time) => (time, AT_A_MOMENT),
        };
        WaitTime {
            time: seconds_and_nanoseconds(time),
            flags,
            clock: STEADY_TIME as u32,
        }
    });
    let (size, time) = time.as_ref().map_or((0, 0), |time| {
        (size_of::<WaitTime>(), time as *const WaitTime as usize)
    });
    let what = if shared { WAIT } else { WAIT_PRIVATE };
    let sleepers = sleepers_at(address);
    sleepers.fetch_add(1, SeqCst);
    let result = _umtx_op(address, what, value as c_ulong, size, time);
    sleepers.fetch_sub(1, SeqCst);
    result == 0 || errno() != TIME_IS_UP
}

fn sleepers_at(address: usize) -> &'static AtomicU32 {
    static SLEEPERS: [AtomicU32; 256] = [const { AtomicU32::new(0) }; 256];
    &SLEEPERS[(address >> 2 ^ address >> 12) % SLEEPERS.len()]
}

pub unsafe fn futex_wake(address: usize, count: i32) -> bool {
    const WAKE_PRIVATE: c_int = 16;
    let somebody_sleeps = sleepers_at(address).load(SeqCst) != 0;
    _umtx_op(address, WAKE_PRIVATE, count as c_ulong, 0, 0) == 0 && somebody_sleeps
}

pub unsafe fn wake_shared(address: usize, count: i32) -> bool {
    const WAKE: c_int = 3;
    _umtx_op(address, WAKE, count as c_ulong, 0, 0) == 0
}
