#![allow(non_camel_case_types)]

use std::ffi::{c_char, c_int, c_long, c_void};
use std::fs::File;
use std::os::fd::{AsRawFd, FromRawFd, IntoRawFd, OwnedFd};
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::Duration;

#[cfg(target_arch = "x86_64")]
pub use crate::host::set_gs;
pub use crate::host::{
    futex_wait, futex_wake, gettid, mmap, munmap, MAP_ANON, MAP_FAILED, MAP_FIXED,
    MAP_FIXED_NOREPLACE, MAP_NORESERVE, MAP_PRIVATE_ANON, PROT_EXEC, PROT_NONE, PROT_RW, PROT_RWX,
};

extern "C" {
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
    #[cfg(target_os = "linux")]
    pub fn sigaction(s: c_int, a: *const SigAction, o: *mut SigAction) -> c_int;
    #[cfg(target_os = "linux")]
    pub fn sigaltstack(a: *const StackT, o: *mut StackT) -> c_int;
    pub fn _exit(c: c_int) -> !;
    pub fn getpid() -> c_int;
    pub fn eventfd(value: u32, flags: c_int) -> c_int;
    pub fn memfd_create(n: *const c_char, f: u32) -> c_int;
    #[cfg(target_os = "linux")]
    pub fn sendmsg(fd: c_int, m: *const MsgHdr, f: c_int) -> isize;
    #[cfg(target_os = "linux")]
    pub fn recvmsg(fd: c_int, m: *mut MsgHdr, f: c_int) -> isize;
    pub fn futimens(fd: c_int, t: *const [i64; 4]) -> c_int;
    pub fn getpagesize() -> c_int;
    #[link_name = "poll"]
    pub fn wait_for_files(files: *mut c_void, count: usize, ms: c_int) -> c_int;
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

#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
pub mod number {
    pub const EXIT: i64 = 60;
    pub const TGKILL: i64 = 234;
    pub const PROCESS_VM_READV: i64 = 310;
}

#[cfg(all(target_os = "linux", target_arch = "aarch64"))]
pub mod number {
    pub const EXIT: i64 = 93;
    pub const TGKILL: i64 = 131;
    pub const PROCESS_VM_READV: i64 = 270;
}

#[cfg(target_os = "linux")]
const PIDFD_OPEN: i64 = 434;

pub fn errno() -> i32 {
    std::io::Error::last_os_error().raw_os_error().unwrap_or(0)
}

#[cfg(target_os = "linux")]
pub unsafe fn exit_thread() -> ! {
    syscall(number::EXIT, 0 as c_long);
    unreachable!()
}

#[cfg(target_os = "freebsd")]
pub unsafe fn exit_thread() -> ! {
    libc::pthread_exit(std::ptr::null_mut())
}

#[cfg(target_os = "linux")]
pub unsafe fn signal_thread(thread: u32, signal: i32) -> i32 {
    syscall(
        number::TGKILL,
        getpid() as c_long,
        thread as c_long,
        signal as c_long,
    ) as i32
}

#[cfg(target_os = "freebsd")]
pub unsafe fn signal_thread(thread: u32, signal: i32) -> i32 {
    libc::thr_kill2(getpid(), thread as c_long, native_signal(signal))
}

#[cfg(target_os = "freebsd")]
const HOST_SIGNALS: [i32; 32] = [
    0, 1, 2, 3, 4, 5, 6, 10, 8, 9, 30, 11, 31, 13, 14, 15, 7, 20, 19, 17, 18, 21, 22, 16, 24, 25,
    26, 27, 28, 23, 29, 12,
];

#[cfg(target_os = "freebsd")]
pub fn native_signal(signal: i32) -> i32 {
    HOST_SIGNALS.get(signal as usize).copied().unwrap_or(signal)
}

#[cfg(target_os = "freebsd")]
pub fn linux_signal(signal: i32) -> i32 {
    HOST_SIGNALS
        .iter()
        .position(|&host| host == signal)
        .map_or(signal, |n| n as i32)
}

#[cfg(target_os = "freebsd")]
pub unsafe fn sigaction(signal: c_int, action: *const SigAction, old: *mut SigAction) -> c_int {
    const FLAGS: [(c_int, c_int); 7] = [
        (1, libc::SA_NOCLDSTOP),
        (2, libc::SA_NOCLDWAIT),
        (4, libc::SA_SIGINFO),
        (0x0800_0000, libc::SA_ONSTACK),
        (0x1000_0000, libc::SA_RESTART),
        (0x4000_0000, libc::SA_NODEFER),
        (0x8000_0000u32 as i32, libc::SA_RESETHAND),
    ];
    let native = action.as_ref().map(|action| {
        let mut mask = std::mem::zeroed::<libc::sigset_t>();
        for signal in 1..32 {
            if action.mask[0] & (1 << (signal - 1)) != 0 {
                libc::sigaddset(&mut mask, native_signal(signal));
            }
        }
        libc::sigaction {
            sa_sigaction: action.handler,
            sa_mask: mask,
            sa_flags: FLAGS
                .iter()
                .filter(|(linux, _)| action.flags & linux != 0)
                .fold(0, |flags, (_, native)| flags | native),
        }
    });
    let mut previous = std::mem::MaybeUninit::uninit();
    let result = libc::sigaction(
        native_signal(signal),
        native.as_ref().map_or(std::ptr::null(), |action| action),
        if old.is_null() {
            std::ptr::null_mut()
        } else {
            previous.as_mut_ptr()
        },
    );
    if result == 0 && !old.is_null() {
        let previous = previous.assume_init();
        let mut action = SigAction {
            handler: previous.sa_sigaction,
            mask: [0; 16],
            restorer: 0,
            flags: FLAGS
                .iter()
                .filter(|(_, native)| previous.sa_flags & native != 0)
                .fold(0, |flags, (linux, _)| flags | linux),
        };
        for signal in 1..32 {
            if libc::sigismember(&previous.sa_mask, native_signal(signal)) == 1 {
                action.mask[0] |= 1 << (signal - 1);
            }
        }
        old.write(action);
    }
    result
}

#[cfg(target_os = "freebsd")]
pub unsafe fn sigaltstack(stack: *const StackT, old: *mut StackT) -> c_int {
    let native = stack.as_ref().map(|s| libc::stack_t {
        ss_sp: s.sp,
        ss_size: s.size,
        ss_flags: s.flags,
    });
    let mut previous = std::mem::MaybeUninit::uninit();
    let result = libc::sigaltstack(
        native.as_ref().map_or(std::ptr::null(), |stack| stack),
        if old.is_null() {
            std::ptr::null_mut()
        } else {
            previous.as_mut_ptr()
        },
    );
    if result == 0 && !old.is_null() {
        let previous = previous.assume_init();
        old.write(StackT {
            sp: previous.ss_sp,
            flags: previous.ss_flags,
            size: previous.ss_size,
        });
    }
    result
}

#[cfg(target_os = "freebsd")]
unsafe fn native_message(message: &MsgHdr) -> libc::msghdr {
    libc::msghdr {
        msg_name: message.name as *mut _,
        msg_namelen: message.namelen,
        msg_iov: message.iov as *mut _,
        msg_iovlen: message.iovlen as c_int,
        msg_control: message.ctl,
        msg_controllen: message.ctllen as libc::socklen_t,
        msg_flags: message.flags,
    }
}

#[cfg(target_os = "linux")]
pub const SEND_NONBLOCK: c_int = 0x40;
#[cfg(target_os = "freebsd")]
pub const SEND_NONBLOCK: c_int = libc::MSG_DONTWAIT;
#[cfg(target_os = "linux")]
pub const SEND_NO_SIGNAL: c_int = 0x4000;
#[cfg(target_os = "freebsd")]
pub const SEND_NO_SIGNAL: c_int = libc::MSG_NOSIGNAL;
#[cfg(target_os = "linux")]
pub const RECV_CLOEXEC: c_int = 0x4000_0000;
#[cfg(target_os = "freebsd")]
pub const RECV_CLOEXEC: c_int = libc::MSG_CMSG_CLOEXEC;

#[cfg(target_os = "freebsd")]
pub unsafe fn sendmsg(fd: c_int, message: *const MsgHdr, flags: c_int) -> isize {
    let source = &*message;
    let mut native = native_message(source);
    if source.ctllen == 0 || source.ctl.is_null() {
        return libc::sendmsg(fd, &native, flags);
    }
    let mut control = vec![0u64; source.ctllen.div_ceil(8)];
    std::ptr::copy_nonoverlapping(
        source.ctl.cast::<u8>(),
        control.as_mut_ptr().cast(),
        source.ctllen,
    );
    let mut at = 0;
    while at + 16 <= source.ctllen {
        let header = control.as_mut_ptr().cast::<u8>().add(at);
        let len = header.cast::<usize>().read_unaligned();
        let kind = header.add(12).cast::<c_int>().read_unaligned();
        let level = header.add(8).cast::<c_int>().read_unaligned();
        if len < 16 || len > source.ctllen - at {
            *__errno_location_native() = libc::EINVAL;
            return -1;
        }
        let level = if level == 1 { libc::SOL_SOCKET } else { level };
        header
            .cast::<libc::cmsghdr>()
            .write_unaligned(libc::cmsghdr {
                cmsg_len: len as libc::socklen_t,
                cmsg_level: level,
                cmsg_type: kind,
            });
        at += len.next_multiple_of(8);
    }
    native.msg_control = control.as_mut_ptr().cast();
    libc::sendmsg(fd, &native, flags)
}

#[cfg(target_os = "freebsd")]
pub unsafe fn recvmsg(fd: c_int, message: *mut MsgHdr, flags: c_int) -> isize {
    let message = &mut *message;
    let mut native = native_message(message);
    let result = libc::recvmsg(fd, &mut native, flags);
    if result < 0 {
        return result;
    }
    message.namelen = native.msg_namelen;
    message.flags = native.msg_flags;
    let used = (native.msg_controllen as usize).min(message.ctllen);
    let buffer = message.ctl.cast::<u8>();
    let (mut input, mut output) = (0, 0);
    while !buffer.is_null() && input + 16 <= used {
        let header = buffer.add(input).cast::<libc::cmsghdr>().read_unaligned();
        let len = header.cmsg_len as usize;
        if len < 16 || len > used - input {
            break;
        }
        let out = buffer.add(output);
        let level = if header.cmsg_level == libc::SOL_SOCKET {
            1
        } else {
            header.cmsg_level
        };
        let (kind, len_out) = if level == 1 && header.cmsg_type == 8 && len >= 40 {
            let from = buffer.add(input + 16).cast::<u32>();
            let credentials = [
                from.add(1).read_unaligned(),
                from.add(2).read_unaligned(),
                from.add(4).read_unaligned(),
            ];
            out.add(16).cast::<[u32; 3]>().write_unaligned(credentials);
            (2, 28)
        } else {
            std::ptr::copy(buffer.add(input + 16), out.add(16), len - 16);
            (header.cmsg_type, len)
        };
        out.cast::<usize>().write_unaligned(len_out);
        out.add(8)
            .cast::<[c_int; 2]>()
            .write_unaligned([level, kind]);
        input += len.next_multiple_of(8);
        output += len_out.next_multiple_of(8);
    }
    message.ctllen = output.min(used);
    result
}

#[cfg(target_os = "freebsd")]
unsafe fn __errno_location_native() -> *mut c_int {
    libc::__error()
}

extern "C" {
    fn pipe2(ends: *mut c_int, flags: c_int) -> c_int;
}

const NOT_KNOWN: i32 = 38;
const NOT_ALLOWED: i32 = 1;
#[cfg(target_os = "linux")]
const CLOSE_ON_START: c_int = 0o2000000;
#[cfg(target_os = "freebsd")]
const CLOSE_ON_START: c_int = libc::O_CLOEXEC;

#[cfg(target_os = "linux")]
pub const CLOSE_ON_START_AND_NEVER_WAIT: c_int = 0x80800;
#[cfg(target_os = "freebsd")]
pub const CLOSE_ON_START_AND_NEVER_WAIT: c_int = 0x100004;
#[cfg(target_os = "linux")]
pub const CLOCK_MONOTONIC: c_int = 1;
#[cfg(target_os = "freebsd")]
pub const CLOCK_MONOTONIC: c_int = 4;

pub unsafe fn ring(bell: c_int) {
    write(bell, &1u64 as *const u64 as *const c_void, 8);
}

#[cfg(target_os = "linux")]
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

#[cfg(target_os = "freebsd")]
pub fn file_for_the_end_of(process: i32) -> Result<OwnedFd, i32> {
    let queue = crate::host::queue::create();
    if queue < 0 {
        return Err(errno());
    }
    let queue = unsafe { OwnedFd::from_raw_fd(queue) };
    if crate::host::queue::watch_process(queue.as_raw_fd(), process) < 0 {
        return Err(errno());
    }
    Ok(queue)
}

#[cfg(target_os = "linux")]
fn bell_for_the_end_of(process: i32) -> Result<OwnedFd, i32> {
    const NO_SUCH_PROCESS: i32 = 3;
    const TIME_BETWEEN_LOOKS: Duration = Duration::from_millis(20);

    state_of(process).ok_or(NO_SUCH_PROCESS)?;
    let bell = unsafe { eventfd(0, CLOSE_ON_START_AND_NEVER_WAIT) };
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

fn state_of(process: i32) -> Option<u8> {
    let line = std::fs::read(format!("/proc/{process}/stat")).ok()?;
    let end_of_the_name = line.iter().rposition(|byte| *byte == b')')?;
    line.get(end_of_the_name + 2).copied()
}

#[cfg(target_os = "linux")]
pub fn freebsd() -> Option<&'static str> {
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

#[cfg(target_os = "freebsd")]
pub fn freebsd() -> Option<&'static str> {
    static VERSION: OnceLock<Option<String>> = OnceLock::new();
    VERSION
        .get_or_init(|| unsafe {
            let mut uts = std::mem::MaybeUninit::<libc::utsname>::uninit();
            if libc::uname(uts.as_mut_ptr()) != 0 {
                return None;
            }
            let uts = uts.assume_init();
            let version = std::ffi::CStr::from_ptr(uts.release.as_ptr()).to_string_lossy();
            Some(format!("FreeBSD {version}"))
        })
        .as_deref()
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

#[cfg(target_os = "linux")]
pub fn name_of(handle: c_int) -> std::io::Result<PathBuf> {
    std::fs::read_link(path_of(handle))
}

#[cfg(target_os = "linux")]
pub fn open_handles() -> Vec<c_int> {
    numbers_in(folder_of_handles())
}

#[cfg(target_os = "freebsd")]
pub fn name_of(handle: c_int) -> std::io::Result<PathBuf> {
    use std::os::unix::ffi::OsStrExt;
    unsafe {
        let mut info = std::mem::zeroed::<libc::kinfo_file>();
        info.kf_structsize = std::mem::size_of_val(&info) as c_int;
        if libc::fcntl(handle, libc::F_KINFO, &mut info as *mut libc::kinfo_file) < 0 {
            return Err(std::io::Error::last_os_error());
        }
        let path = std::ffi::CStr::from_ptr(info.kf_path.as_ptr()).to_bytes();
        if path.is_empty() {
            return Err(std::io::Error::from(std::io::ErrorKind::NotFound));
        }
        Ok(PathBuf::from(std::ffi::OsStr::from_bytes(path)))
    }
}

#[cfg(target_os = "freebsd")]
pub fn open_handles() -> Vec<c_int> {
    #[link(name = "util")]
    extern "C" {
        fn kinfo_getfile(pid: c_int, count: *mut c_int) -> *mut libc::kinfo_file;
    }

    unsafe {
        let mut count = 0;
        let entries = kinfo_getfile(getpid(), &mut count);
        if entries.is_null() {
            return Vec::new();
        }
        let fds = std::slice::from_raw_parts(entries, count.max(0) as usize)
            .iter()
            .filter_map(|entry| (entry.kf_fd >= 0).then_some(entry.kf_fd))
            .collect();
        libc::free(entries.cast());
        fds
    }
}

pub fn threads() -> Vec<u32> {
    numbers_in("/proc/self/task")
}

fn numbers_in<T: std::str::FromStr>(folder: &str) -> Vec<T> {
    let entries = std::fs::read_dir(folder).into_iter().flatten().flatten();
    entries
        .filter_map(|entry| entry.file_name().to_str()?.parse().ok())
        .collect()
}

pub unsafe fn read_carefully(from: usize, size: usize, to: usize) -> bool {
    #[cfg(target_os = "linux")]
    {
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
    }
    read_through_pipe(from, size, to)
}

unsafe fn read_through_pipe(from: usize, size: usize, to: usize) -> bool {
    let mut ends = [0; 2];
    if pipe2(ends.as_mut_ptr(), CLOSE_ON_START) != 0 {
        return false;
    }
    let mut done = 0;
    while done < size {
        let part = (size - done).min(4096);
        let count = write(ends[1], (from + done) as *const c_void, part);
        if count <= 0 || read(ends[0], (to + done) as *mut c_void, count as usize) != count {
            break;
        }
        done += count as usize;
    }
    close(ends[0]);
    close(ends[1]);
    done == size
}

pub fn page_size() -> usize {
    static SIZE: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
    *SIZE.get_or_init(|| unsafe { getpagesize() } as usize)
}

pub fn page_start(address: usize) -> usize {
    address & !(page_size() - 1)
}

pub fn whole_pages(size: usize) -> usize {
    size.next_multiple_of(page_size())
}

pub fn own_base() -> usize {
    extern "C" {
        static __ehdr_start: u8;
    }
    &raw const __ehdr_start as usize
}
