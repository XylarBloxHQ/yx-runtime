use std::ffi::{c_char, c_int, c_long, c_ulong, c_void, CString};
use std::fs::File;
use std::os::fd::{AsRawFd, FromRawFd, IntoRawFd, OwnedFd};
use std::os::linux::net::SocketAddrExt;
use std::os::unix::net::SocketAddr;
use std::path::PathBuf;
use std::sync::atomic::AtomicBool;
use std::sync::OnceLock;
use std::time::Duration;

use super::{close, errno, getpid, new_bell, numbers_in, read_through_pipe, ring};
use super::{getsockopt, read, seconds_and_nanoseconds, setsockopt, Limit};
use crate::order::*;

mod facts;
pub use facts::*;

extern "C" {
    pub fn syscall(n: c_long, ...) -> c_long;
    fn inotify_init1(flags: c_int) -> c_int;
    #[link_name = "inotify_add_watch"]
    pub fn watch_folder(watch: c_int, path: *const c_char, what: u32) -> c_int;
    #[link_name = "inotify_rm_watch"]
    pub fn unwatch_folder(watch: c_int, folder: c_int) -> c_int;
    fn ppoll(files: *mut Watched, count: u64, time: *const [i64; 2], signals: usize) -> c_int;
    fn epoll_create1(flags: c_int) -> c_int;
    fn epoll_ctl(queue: c_int, what: c_int, file: c_int, event: *const Event) -> c_int;
    fn epoll_wait(queue: c_int, events: *mut Event, room: c_int, milliseconds: c_int) -> c_int;
}

#[repr(C)]
pub struct SigAction {
    pub handler: usize,
    mask: [u64; 16],
    pub flags: c_int,
    restorer: usize,
}

impl SigAction {
    pub fn new(handler: usize, blocked: u64, flags: c_int) -> SigAction {
        let mut mask = [0; 16];
        mask[0] = blocked;
        SigAction {
            handler,
            mask,
            flags,
            restorer: 0,
        }
    }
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

#[repr(C)]
#[cfg_attr(target_arch = "x86_64", repr(packed))]
#[derive(Clone, Copy, Default)]
pub struct Event {
    pub what: u32,
    pub id: u64,
}

#[cfg(target_arch = "x86_64")]
mod number {
    pub const GETTID: i64 = 186;
    pub const EXIT: i64 = 60;
    pub const FUTEX: i64 = 202;
    pub const TGKILL: i64 = 234;
    pub const PROCESS_VM_READV: i64 = 310;
}

#[cfg(target_arch = "aarch64")]
mod number {
    pub const GETTID: i64 = 178;
    pub const EXIT: i64 = 93;
    pub const FUTEX: i64 = 98;
    pub const TGKILL: i64 = 131;
    pub const PROCESS_VM_READV: i64 = 270;
}

const PIDFD_OPEN: i64 = 434;
const EPOLL_PWAIT2: i64 = 441;

pub const MAP_PRIVATE_ANON: c_int = 0x22;
pub const MAP_NORESERVE: c_int = 0x4000;
pub const MAP_FIXED_NOREPLACE: c_int = 0x100000;

pub const CLOSE_ON_START: c_int = 0o2000000;
pub const NEVER_WAIT: c_int = 0x800;
pub const TIME_OF_DAY: c_int = 0;
pub const STEADY_TIME: c_int = 1;
pub(super) const COUNT_TO_READ: c_ulong = 0x541b;
pub(super) const COUNT_NOT_SENT: c_ulong = 0x5411;

pub const SOCKET: c_int = 1;
pub const ERROR_OF_THE_SOCKET: c_int = 4;
pub const SEND_BUFFER: c_int = 7;
pub const IS_LISTENING: c_int = 30;
pub const SOCKET_CLOSES_ON_START: c_int = CLOSE_ON_START;
pub const SOCKET_NEVER_WAITS: c_int = NEVER_WAIT;
pub const WITHOUT_A_SIGNAL: c_int = 0x4000;
pub const WITHOUT_WAITING: c_int = 0x40;
pub const FILES_CLOSE_ON_START: c_int = 0x4000_0000;
pub(super) const FILES_OR_PEOPLE: c_int = 1;
pub(super) const FILES: c_int = 1;
pub(super) const PEOPLE: c_int = 2;

pub const TRY_AGAIN: i32 = 11;
pub const TIME_IS_UP: i32 = 110;
pub const ADDRESS_TAKEN: i32 = 98;
pub const NOBODY_LISTENS: i32 = 111;
pub const RESET: i32 = 104;
pub const NOT_CONNECTED: i32 = 107;
pub const NO_SUCH_ATTRIBUTE: i32 = 61;
pub const NOT_KNOWN: i32 = 38;
const NOT_ALLOWED: i32 = 1;

pub const LIBRARIES: [&str; 3] = ["libc.so.6", "libm.so.6", "libgcc_s.so.1"];

pub const FREE_SIGNAL: c_int = 47;
pub const SIGNAL_WITH_FACTS: c_int = 0x1800_0004;

pub fn gettid() -> u32 {
    unsafe { syscall(number::GETTID) as u32 }
}

pub fn is_main_thread(thread: u32) -> bool {
    static PROCESS: OnceLock<u32> = OnceLock::new();
    thread == *PROCESS.get_or_init(|| unsafe { getpid() } as u32)
}

#[cfg(target_arch = "x86_64")]
pub unsafe fn set_gs(p: usize) {
    syscall(158, 0x1001 as c_long, p);
}

pub unsafe fn exit_thread() -> ! {
    syscall(number::EXIT, 0 as c_long);
    unreachable!()
}

pub unsafe fn signal_thread(thread: u32, signal: c_int) -> bool {
    let (process, thread) = (getpid() as c_long, thread as c_long);
    syscall(number::TGKILL, process, thread, signal as c_long) == 0
}

#[repr(C)]
struct Watched {
    file: c_int,
    wanted: i16,
    seen: i16,
}

pub fn new_queue() -> c_int {
    unsafe { epoll_create1(CLOSE_ON_START) }
}

pub fn watch(queue: c_int, file: c_int, event: Event) -> i32 {
    const ADD: c_int = 1;
    const CHANGE: c_int = 3;
    let changed = [CHANGE, ADD]
        .into_iter()
        .any(|what| unsafe { epoll_ctl(queue, what, file, &event) == 0 });
    if changed {
        0
    } else {
        errno()
    }
}

pub fn unwatch(queue: c_int, file: c_int) {
    const REMOVE: c_int = 2;
    unsafe { epoll_ctl(queue, REMOVE, file, std::ptr::null()) };
}

pub fn wait_for_events(queue: c_int, events: &mut [Event], left: Option<u64>) -> i64 {
    static OLD_KERNEL: AtomicBool = AtomicBool::new(false);
    let time = left.map(seconds_and_nanoseconds);
    let time = time
        .as_ref()
        .map_or(std::ptr::null(), |time| time as *const [i64; 2]);
    if !OLD_KERNEL.load(Relaxed) {
        let count = unsafe {
            syscall(
                EPOLL_PWAIT2,
                queue as c_long,
                events.as_mut_ptr(),
                events.len(),
                time,
                0usize,
                8usize,
            )
        };
        if count >= 0 || errno() != NOT_KNOWN {
            return count;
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
        return ready as i64;
    }
    unsafe { epoll_wait(queue, events.as_mut_ptr(), events.len() as c_int, 0) as i64 }
}

pub fn file_for_the_end_of(process: i32) -> Result<OwnedFd, i32> {
    let file = unsafe { syscall(PIDFD_OPEN, process as c_long, 0 as c_long) as c_int };
    if file >= 0 {
        return Ok(unsafe { OwnedFd::from_raw_fd(file) });
    }
    match errno() {
        NOT_KNOWN => bell_for_the_end_of(process),
        error => Err(error),
    }
}

fn bell_for_the_end_of(process: i32) -> Result<OwnedFd, i32> {
    const NO_SUCH_PROCESS: i32 = 3;
    const TIME_BETWEEN_LOOKS: Duration = Duration::from_millis(20);

    state_of(process).ok_or(NO_SUCH_PROCESS)?;
    let bell = new_bell();
    if bell < 0 {
        return Err(errno());
    }
    let bell = unsafe { OwnedFd::from_raw_fd(bell) };
    let ours = bell.try_clone().map_err(|_| errno())?;
    std::thread::spawn(move || {
        while state_of(process).is_some_and(|state| !matches!(state, b'Z' | b'X')) {
            std::thread::sleep(TIME_BETWEEN_LOOKS);
        }
        unsafe { ring(ours.as_raw_fd()) };
    });
    Ok(bell)
}

pub fn new_folder_watch() -> c_int {
    unsafe { inotify_init1(CLOSE_ON_START | NEVER_WAIT) }
}

const CHANGES: [(u32, u32); 6] = [(1, 0x400), (2, 2), (4, 2), (8, 4), (0x10, 4), (0x20, 0x800)];

pub fn file_for_changes_of(file: c_int, what: u32) -> Result<OwnedFd, i32> {
    let name = name_of(file).unwrap_or_default();
    let name = CString::new(name.as_os_str().as_encoded_bytes()).unwrap_or_default();
    let wanted = CHANGES
        .iter()
        .filter(|(mac, _)| what & mac != 0)
        .fold(0, |all, (_, linux)| all | linux);
    unsafe {
        let changes = new_folder_watch();
        if changes < 0 {
            return Err(errno());
        }
        let changes = OwnedFd::from_raw_fd(changes);
        if watch_folder(changes.as_raw_fd(), name.as_ptr(), wanted) < 0 {
            return Err(errno());
        }
        Ok(changes)
    }
}

pub fn changes_in(file: c_int) -> u32 {
    let mut words = [0u32; 1024];
    let size = unsafe { read(file, words.as_mut_ptr() as *mut c_void, 4096) };
    let (mut place, mut seen) = (0, 0);
    while place + 16 <= size.max(0) as usize {
        seen |= words[place / 4 + 1];
        place += 16 + words[place / 4 + 3] as usize;
    }
    CHANGES
        .iter()
        .filter(|(_, linux)| seen & linux != 0)
        .fold(0, |all, (mac, _)| all | mac)
}

fn state_of(process: i32) -> Option<u8> {
    let line = std::fs::read(format!("/proc/{process}/stat")).ok()?;
    let end_of_the_name = line.iter().rposition(|byte| *byte == b')')?;
    line.get(end_of_the_name + 2).copied()
}

pub fn is_running(process: i32) -> bool {
    state_of(process).is_some_and(|state| state != b'Z')
}

pub fn freebsd_below() -> Option<&'static str> {
    extern "C" {
        fn uname(names: *mut [[u8; 65]; 6]) -> c_int;
    }
    static VERSION: OnceLock<Option<String>> = OnceLock::new();
    let version = VERSION.get_or_init(|| {
        let mut names = [[0; 65]; 6];
        unsafe { uname(&mut names) };
        let text = String::from_utf8_lossy(&names[3]);
        let mut words = text.split([' ', '\0']);
        (words.next()? == "FreeBSD").then(|| format!("FreeBSD {}", words.next().unwrap_or("")))
    });
    version.as_deref()
}

fn folder_of_handles() -> &'static str {
    const FOLDERS: [&str; 2] = ["/proc/self/fd", "/dev/fd"];
    static FOLDER: OnceLock<&str> = OnceLock::new();
    FOLDER.get_or_init(|| {
        let example = File::open("/").map_or(0, IntoRawFd::into_raw_fd);
        let works = |folder: &&str| std::fs::read_link(format!("{folder}/{example}")).is_ok();
        let found = FOLDERS.into_iter().find(works).unwrap_or(FOLDERS[0]);
        unsafe { close(example) };
        found
    })
}

pub fn path_of(handle: c_int) -> String {
    format!("{}/{handle}", folder_of_handles())
}

pub fn name_of(handle: c_int) -> std::io::Result<PathBuf> {
    std::fs::read_link(path_of(handle))
}

pub fn own_program() -> Option<PathBuf> {
    let path = std::fs::read_link("/proc/self/exe").ok()?;
    let name = path.to_string_lossy();
    let replaced = name.strip_suffix(" (deleted)").map(PathBuf::from);
    Some(
        replaced
            .filter(|path| path.exists())
            .unwrap_or(path.clone()),
    )
}

pub fn open_handles() -> Vec<c_int> {
    numbers_in(folder_of_handles())
}

pub fn threads() -> Vec<u32> {
    numbers_in("/proc/self/task")
}

pub unsafe fn read_carefully(from: usize, size: usize, to: usize) -> bool {
    let (own, other) = ([to, size], [from, size]);
    let count = syscall(
        number::PROCESS_VM_READV,
        getpid() as c_long,
        own.as_ptr(),
        1 as c_long,
        other.as_ptr(),
        1 as c_long,
        0 as c_long,
    );
    if count >= 0 || ![NOT_KNOWN, NOT_ALLOWED].contains(&errno()) {
        return count == size as i64;
    }
    read_through_pipe(from, size, to)
}

pub(super) unsafe fn sender_in(place: usize) -> [u32; 3] {
    crate::util::read_at(place)
}

pub(super) fn other_end_of(socket: c_int) -> Option<[u32; 3]> {
    const OTHER_END: c_int = 17;
    let mut who = [0, !0, !0];
    let mut size = size_of_val(&who) as u32;
    let to = &raw mut who as *mut c_void;
    let known = unsafe { getsockopt(socket, SOCKET, OTHER_END, to, &mut size) == 0 };
    known.then_some(who)
}

pub fn make_room_for_packets(_socket: c_int) {}

pub fn tell_who_sends(socket: c_int) {
    const WITH_THE_SENDER: c_int = 16;
    let on: c_int = 1;
    let from = &raw const on as *const c_void;
    unsafe { setsockopt(socket, SOCKET, WITH_THE_SENDER, from, 4) };
}

pub fn unix_address(path: &[u8]) -> ([u8; 110], u32) {
    let mut bytes = [0; 110];
    let count = path.len().min(108);
    bytes[0] = super::UNIX as u8;
    bytes[2..2 + count].copy_from_slice(&path[..count]);
    (bytes, count as u32 + 2)
}

pub fn address_without_a_file(name: &[u8]) -> std::io::Result<SocketAddr> {
    SocketAddr::from_abstract_name(name)
}

pub unsafe fn wait_at(address: usize, value: u32, limit: Option<Limit>, shared: bool) -> bool {
    const WAIT: c_long = 0;
    const WAIT_UNTIL: c_long = 9;
    const PRIVATE: c_long = 128;
    const EVERYBODY: c_long = 0xffff_ffff;
    let (what, time) = match limit {
        None => (WAIT, None),
        Some(Limit::For(time)) => (WAIT, Some(seconds_and_nanoseconds(time))),
        Some(Limit::Until(time)) => (WAIT_UNTIL, Some(seconds_and_nanoseconds(time))),
    };
    let time = time.as_ref().map_or(std::ptr::null(), |time| time.as_ptr());
    let what = what | if shared { 0 } else { PRIVATE };
    let result = syscall(
        number::FUTEX,
        address,
        what,
        value as c_long,
        time,
        0usize,
        EVERYBODY,
    );
    result == 0 || errno() != TIME_IS_UP
}

unsafe fn wake(address: usize, count: i32, private: c_long) -> bool {
    const WAKE: c_long = 1;
    syscall(number::FUTEX, address, WAKE | private, count as c_long) > 0
}

pub unsafe fn futex_wake(address: usize, count: i32) -> bool {
    wake(address, count, 128)
}

pub unsafe fn wake_shared(address: usize, count: i32) -> bool {
    wake(address, count, 0)
}
