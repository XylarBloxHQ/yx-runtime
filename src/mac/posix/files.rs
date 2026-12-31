use crate::order::*;
use std::collections::HashMap;
use std::ffi::{c_int, CString};
use std::fs::File;
use std::mem::ManuallyDrop;
use std::os::fd::FromRawFd;
use std::sync::atomic::AtomicUsize;
use std::sync::{Mutex, OnceLock};

use super::kq;
use crate::mac;
use crate::mac::system::{self, fail, folder_fd, put_stat};
use crate::sys;
use crate::util::*;

#[cfg(target_os = "freebsd")]
#[path = "freebsd_xattr.rs"]
mod freebsd_xattr;

mod c {
    #[cfg(target_os = "freebsd")]
    pub use super::freebsd_xattr::*;

    use std::ffi::c_int;

    extern "C" {
        pub fn fchmodat(d: c_int, p: *const u8, m: u32, f: c_int) -> c_int;
        pub fn fchownat(d: c_int, p: *const u8, u: u32, g: u32, f: c_int) -> c_int;
        pub fn mkdirat(d: c_int, p: *const u8, m: u32) -> c_int;
        pub fn renameat2(d: c_int, p: *const u8, e: c_int, q: *const u8, f: u32) -> c_int;
        pub fn faccessat(d: c_int, p: *const u8, m: c_int, f: c_int) -> c_int;
        pub fn readlinkat(d: c_int, p: *const u8, b: usize, n: usize) -> isize;
        #[cfg(target_os = "linux")]
        pub fn statfs(p: *const u8, b: *mut [i64; 15]) -> c_int;
        #[cfg(target_os = "linux")]
        pub fn fstatfs(f: c_int, b: *mut [i64; 15]) -> c_int;
        pub fn utimes(p: *const u8, t: *const [i64; 4]) -> c_int;
        pub fn lutimes(p: *const u8, t: *const [i64; 4]) -> c_int;
        pub fn futimes(f: c_int, t: *const [i64; 4]) -> c_int;
        pub fn ioctl(f: c_int, r: usize, a: usize) -> c_int;
        pub fn tcgetattr(f: c_int, t: *mut [u32; 16]) -> c_int;
        pub fn tcsetattr(f: c_int, a: c_int, t: *const [u32; 16]) -> c_int;
        pub fn getrlimit(r: c_int, l: *mut [u64; 2]) -> c_int;
        pub fn setrlimit(r: c_int, l: *const [u64; 2]) -> c_int;
        pub fn getenv(n: *const u8) -> usize;
        pub fn getuid() -> u32;
        #[cfg(target_os = "linux")]
        pub fn getpwuid_r(u: u32, p: *mut [usize; 6], b: usize, n: usize, r: *mut usize) -> c_int;

        #[cfg(target_os = "linux")]
        pub fn getpwnam_r(
            u: *const u8,
            p: *mut [usize; 6],
            b: usize,
            n: usize,
            r: *mut usize,
        ) -> c_int;

        #[cfg(target_os = "linux")]
        pub fn getxattr(p: *const u8, n: *const u8, v: usize, s: usize) -> isize;
        #[cfg(target_os = "linux")]
        pub fn lgetxattr(p: *const u8, n: *const u8, v: usize, s: usize) -> isize;
        #[cfg(target_os = "linux")]
        pub fn fgetxattr(f: c_int, n: *const u8, v: usize, s: usize) -> isize;
        #[cfg(target_os = "linux")]
        pub fn setxattr(p: *const u8, n: *const u8, v: usize, s: usize, f: c_int) -> c_int;
        #[cfg(target_os = "linux")]
        pub fn lsetxattr(p: *const u8, n: *const u8, v: usize, s: usize, f: c_int) -> c_int;
        #[cfg(target_os = "linux")]
        pub fn fsetxattr(d: c_int, n: *const u8, v: usize, s: usize, f: c_int) -> c_int;
        #[cfg(target_os = "linux")]
        pub fn removexattr(p: *const u8, n: *const u8) -> c_int;
        #[cfg(target_os = "linux")]
        pub fn lremovexattr(p: *const u8, n: *const u8) -> c_int;
        #[cfg(target_os = "linux")]
        pub fn fremovexattr(f: c_int, n: *const u8) -> c_int;
        #[cfg(target_os = "linux")]
        pub fn listxattr(p: *const u8, b: *mut u8, n: usize) -> isize;
        pub fn msync(a: usize, n: usize, f: c_int) -> c_int;
        pub fn mlock(a: usize, n: usize) -> c_int;
        pub fn sem_open(n: *const u8, f: c_int, m: u32, v: u32) -> usize;
        pub fn pathconf(p: *const u8, n: c_int) -> i64;
        pub fn shm_open(n: *const u8, f: c_int, m: u32) -> c_int;
        pub fn shm_unlink(n: *const u8) -> c_int;
        pub fn gettimeofday(t: *mut [i64; 2], z: usize) -> c_int;
    }
}

fn bits(value: u64, t: &[(u64, u64)], back: bool) -> u64 {
    t.iter()
        .map(|(m, l)| if back { (l, m) } else { (m, l) })
        .filter(|(a, _)| value & **a == **a)
        .map(|(_, b)| *b)
        .sum()
}

const IFLAG: &[(u64, u64)] = &[
    (1, 1),
    (2, 2),
    (4, 4),
    (8, 8),
    (0x10, 0x10),
    (0x20, 0x20),
    (0x40, 0x40),
    (0x80, 0x80),
    (0x100, 0x100),
    (0x200, 0x400),
    (0x400, 0x1000),
    (0x800, 0x800),
    (0x2000, 0x2000),
    (0x4000, 0x4000),
];

const OFLAG: &[(u64, u64)] = &[
    (1, 1),
    (2, 4),
    (4, 0x1800),
    (0x10, 8),
    (0x20, 0x10),
    (0x40, 0x20),
];

const CFLAG: &[(u64, u64)] = &[
    (0x100, 0x10),
    (0x200, 0x20),
    (0x400, 0x40),
    (0x800, 0x80),
    (0x1000, 0x100),
    (0x2000, 0x200),
    (0x4000, 0x400),
    (0x8000, 0x800),
    (0x30000, 0x8000_0000),
];

const LFLAG: &[(u64, u64)] = &[
    (1, 0x800),
    (2, 0x10),
    (4, 0x20),
    (8, 8),
    (0x10, 0x40),
    (0x20, 0x400),
    (0x40, 0x200),
    (0x80, 1),
    (0x100, 2),
    (0x400, 0x8000),
    (0x40_0000, 0x100),
    (0x80_0000, 0x1000),
    (0x2000_0000, 0x4000),
    (0x8000_0000, 0x80),
];

const CC: &[(usize, usize)] = &[
    (0, 4),
    (1, 11),
    (2, 16),
    (3, 2),
    (4, 14),
    (5, 3),
    (6, 12),
    (8, 0),
    (9, 1),
    (10, 10),
    (12, 8),
    (13, 9),
    (14, 15),
    (15, 13),
    (16, 6),
    (17, 5),
];

fn limit(result: c_int) -> Option<c_int> {
    [0, 1, 2, 3, 4, 9, 8, 6, 7]
        .get((result & 0xfff) as usize)
        .copied()
}

unsafe fn times(t: *const [i64; 4]) -> Option<[i64; 4]> {
    t.as_ref()
        .map(|t| [t[0], t[1] as i32 as i64, t[2], t[3] as i32 as i64])
}

fn ptr<T>(o: &Option<T>) -> *const T {
    o.as_ref().map_or(std::ptr::null(), |t| t)
}

unsafe fn put_passwd(list: &[usize; 6], o: usize) {
    let home = if list[2] as u32 == c::getuid() {
        home()
    } else {
        list[4]
    };
    for (k, v) in [
        list[0],
        list[1],
        list[2],
        0,
        c"".as_ptr() as usize,
        list[3],
        home,
        list[5],
        0,
        0,
    ]
    .iter()
    .enumerate()
    {
        write_at(o + k * 8, *v);
    }
}

fn home() -> usize {
    static H: std::sync::OnceLock<CString> = std::sync::OnceLock::new();
    H.get_or_init(|| CString::new(crate::mac::foundation::home()).unwrap_or_default())
        .as_ptr() as usize
}

unsafe fn attr(n: *const u8) -> CString {
    CString::new(format!("user.{}", astr(n))).unwrap()
}

unsafe fn no_attr(result: isize) -> isize {
    #[cfg(target_os = "linux")]
    const NO_ATTRIBUTE: i32 = 61;
    #[cfg(target_os = "freebsd")]
    const NO_ATTRIBUTE: i32 = libc::ENOATTR;
    if result < 0 && sys::errno() == NO_ATTRIBUTE {
        fail(93);
    }
    result
}

fn mount(path: &str) -> (String, String, String) {
    let real = std::fs::canonicalize(path).map_or(path.to_string(), |p| p.to_string_lossy().into());
    let text = std::fs::read_to_string("/proc/self/mountinfo").unwrap_or_default();
    let mut best = ("/".to_string(), "unknown".to_string(), "none".to_string());
    for line in text.lines() {
        let Some((a, b)) = line.split_once(" - ") else {
            continue;
        };
        let Some(message) = a.split(' ').nth(4) else {
            continue;
        };
        let m = message.replace("\\040", " ");
        let inside = m == "/" || real == m || real.starts_with(&format!("{m}/"));
        if inside && m.len() >= best.0.len() {
            let mut parts = b.split(' ');
            best = (
                m,
                parts.next().unwrap_or("").into(),
                parts.next().unwrap_or("").into(),
            );
        }
    }
    best
}

unsafe fn put_statfs(list: &[i64; 15], path: &str, pointer: usize) {
    std::ptr::write_bytes(pointer as *mut u8, 0, 2168);
    write_at(pointer, list[1] as u32);
    write_at(pointer + 4, list[1] as i32);
    for (k, v) in [list[2], list[3], list[4], list[5], list[6], list[7]]
        .iter()
        .enumerate()
    {
        write_at(pointer + 8 + k * 8, *v);
    }
    write_at(pointer + 60, list[0] as u32);
    write_at(pointer + 64, 0x1000u32 | (list[10] & 1) as u32);
    let (message, key, text) = mount(path);
    put_ansi(&key[..key.len().min(15)], (pointer + 72) as *mut u8, 16);
    put_ansi(
        &message[..message.len().min(1023)],
        (pointer + 88) as *mut u8,
        1024,
    );
    put_ansi(
        &text[..text.len().min(1023)],
        (pointer + 1112) as *mut u8,
        1024,
    );
}

unsafe extern "C" fn readdir_r(d: usize, e: usize, r: *mut usize) -> c_int {
    let x = system::mac_readdir(d);
    if x == 0 {
        *r = 0;
        return 0;
    }
    std::ptr::copy_nonoverlapping(
        x as *const u8,
        e as *mut u8,
        22 + read_at::<u16>(x + 18) as usize,
    );
    *r = e;
    0
}

unsafe extern "C" fn scandir(
    pointer: *const std::ffi::c_char,
    out: *mut usize,
    pick: usize,
    order: usize,
) -> c_int {
    extern "C" {
        fn opendir(pointer: *const std::ffi::c_char) -> usize;
        fn closedir(d: usize) -> c_int;
    }
    let d = opendir(pointer);
    if d == 0 {
        return -1;
    }
    let mut list = vec![];
    loop {
        let e = system::mac_readdir(d);
        if e == 0 {
            break;
        }
        if pick != 0 && std::mem::transmute::<usize, extern "C" fn(usize) -> c_int>(pick)(e) == 0 {
            continue;
        }
        let n = (22 + read_at::<u16>(e + 18) as usize + 3) & !3;
        let m = mac::malloc(n);
        std::ptr::copy_nonoverlapping(e as *const u8, m as *mut u8, n);
        write_at(m + 16, n as u16);
        list.push(m);
    }
    closedir(d);
    if order != 0 {
        let f =
            std::mem::transmute::<usize, extern "C" fn(*const usize, *const usize) -> c_int>(order);
        list.sort_by(|a, b| f(a, b).cmp(&0));
    }
    let l = mac::malloc((list.len() * 8).max(8));
    std::ptr::copy_nonoverlapping(list.as_ptr(), l as *mut usize, list.len());
    *out = l;
    list.len() as c_int
}

unsafe extern "C" fn alphasort(a: *const usize, b: *const usize) -> c_int {
    astr((*a + 21) as *const u8).cmp(&astr((*b + 21) as *const u8)) as c_int
}

#[cfg(target_os = "linux")]
unsafe extern "C" fn mac_statfs(p: *const u8, o: usize) -> c_int {
    let mut list = [0; 15];
    let result = c::statfs(p, &mut list);
    if result == 0 {
        put_statfs(&list, &astr(p), o);
    }
    result
}

#[cfg(target_os = "linux")]
unsafe extern "C" fn mac_fstatfs(f: c_int, o: usize) -> c_int {
    let mut list = [0; 15];
    let result = c::fstatfs(f, &mut list);
    if result == 0 {
        put_statfs(&list, &sys::path_of(f), o);
    }
    result
}

#[cfg(target_os = "freebsd")]
unsafe fn freebsd_statfs(call: impl FnOnce(*mut libc::statfs) -> c_int, out: usize) -> c_int {
    let mut buffer = std::mem::MaybeUninit::uninit();
    let result = call(buffer.as_mut_ptr());
    if result != 0 {
        return result;
    }
    let stat = buffer.assume_init();
    std::ptr::write_bytes(out as *mut u8, 0, 2168);
    write_at(out, stat.f_bsize as u32);
    write_at(out + 4, stat.f_iosize as i32);
    write_at(
        out + 8,
        [
            stat.f_blocks,
            stat.f_bfree,
            stat.f_bavail.max(0) as u64,
            stat.f_files,
            stat.f_ffree.max(0) as u64,
        ],
    );
    std::ptr::copy_nonoverlapping(
        &raw const stat.f_fsid as *const u8,
        (out + 48) as *mut u8,
        8,
    );
    write_at(out + 60, stat.f_type);
    write_at(out + 64, stat.f_flags as u32);
    let put = |text: &[std::ffi::c_char], offset: usize| {
        std::ptr::copy_nonoverlapping(
            text.as_ptr().cast::<u8>(),
            (out + offset) as *mut u8,
            text.len(),
        );
    };
    put(&stat.f_fstypename, 72);
    put(&stat.f_mntonname, 88);
    put(&stat.f_mntfromname, 1112);
    0
}

#[cfg(target_os = "freebsd")]
unsafe extern "C" fn mac_statfs(p: *const u8, out: usize) -> c_int {
    freebsd_statfs(|s| libc::statfs(p.cast(), s), out)
}

#[cfg(target_os = "freebsd")]
unsafe extern "C" fn mac_fstatfs(fd: c_int, out: usize) -> c_int {
    freebsd_statfs(|s| libc::fstatfs(fd, s), out)
}

const INVALID: i32 = 22;
const NOT_SUPPORTED: i32 = 45;

crate::apis_c! {
    fn close(f: c_int) -> c_int {
        kq::closed(f);
        sys::close(f)
    }

    fn fchmodat(d: c_int, p: *const u8, m: u32, f: c_int) -> c_int {
        c::fchmodat(folder_fd(d), p, m, if f & 0x20 != 0 { 0x100 } else { 0 })
    }

    fn fchownat(d: c_int, p: *const u8, u: u32, g: u32, f: c_int) -> c_int {
        c::fchownat(folder_fd(d), p, u, g, if f & 0x20 != 0 { 0x100 } else { 0 })
    }

    fn fclonefileat(from: c_int, folder: c_int, to: *const u8, how: u32) -> c_int {
        fail(NOT_SUPPORTED)
    }

    fn clonefileat(
        folder: c_int,
        from: *const u8,
        folder_of_the_new: c_int,
        to: *const u8,
        how: u32,
    ) -> c_int {
        fail(NOT_SUPPORTED)
    }

    fn clonefile(from: *const u8, to: *const u8, how: u32) -> c_int {
        fail(NOT_SUPPORTED)
    }

    fn copyfile_state_alloc() -> *mut u64 {
        mac::malloc(size_of::<u64>()) as *mut u64
    }

    fn copyfile_state_free(copied: *mut u64) -> c_int {
        mac::free(copied as usize);
        0
    }

    fn copyfile_state_get(copied: *const u64, what: u32, to: *mut u64) -> c_int {
        const COPIED: u32 = 8;
        if what != COPIED || copied.is_null() {
            return fail(INVALID);
        }
        *to = *copied;
        0
    }

    fn fcopyfile(from: c_int, to: c_int, copied: *mut u64, what: u32) -> c_int {
        const RIGHTS: u32 = 2;
        const CONTENT: u32 = 8;
        let from = ManuallyDrop::new(File::from_raw_fd(from));
        let to = ManuallyDrop::new(File::from_raw_fd(to));
        let copy = || {
            if what & RIGHTS != 0 {
                to.set_permissions(from.metadata()?.permissions())?;
            }
            if what & CONTENT == 0 {
                return Ok(0);
            }
            std::io::copy(&mut &*from, &mut &*to)
        };
        match copy() {
            Ok(count) => {
                if !copied.is_null() {
                    *copied = count;
                }
                0
            }
            Err(_) => -1,
        }
    }

    fn mkdirat(d: c_int, p: *const u8, m: u32) -> c_int {
        c::mkdirat(folder_fd(d), p, m)
    }

    fn readlinkat(d: c_int, p: *const u8, b: usize, n: usize) -> isize {
        c::readlinkat(folder_fd(d), p, b, n)
    }

    fn renameat(d: c_int, p: *const u8, e: c_int, q: *const u8) -> c_int {
        c::renameat2(folder_fd(d), p, folder_fd(e), q, 0)
    }

    fn renamex_np(p: *const u8, q: *const u8, f: u32) -> c_int {
        c::renameat2(
            -100,
            p,
            -100,
            q,
            if f & 2 != 0 { 2 } else { 0 } | if f & 4 != 0 { 1 } else { 0 },
        )
    }

    fn faccessat(d: c_int, p: *const u8, m: c_int, f: c_int) -> c_int {
        c::faccessat(folder_fd(d), p, m, if f & 0x10 != 0 { 0x200 } else { 0 })
    }

    fn utimes(p: *const u8, t: *const [i64; 4]) -> c_int {
        c::utimes(p, ptr(&times(t)))
    }

    fn lutimes(p: *const u8, t: *const [i64; 4]) -> c_int {
        c::lutimes(p, ptr(&times(t)))
    }

    fn futimes(f: c_int, t: *const [i64; 4]) -> c_int {
        c::futimes(f, ptr(&times(t)))
    }

    fn fsctl(p: usize, r: usize, d: usize, o: u32) -> c_int {
        fail(45)
    }

    fn pathconf(p: *const u8, n: c_int) -> i64 {
        match n {
            1..=9 if n != 5 => c::pathconf(p, n - 1),
            5 => 1024,
            10 => 255,
            11 | 12 => 1,
            18 => 64,
            24 => 1023,
            26 => 18,
            _ => fail(22) as i64,
        }
    }

    fn ioctl(f: c_int, r: usize, a: usize) -> c_int {
        let l = match r as u32 {
            0xc120_6949 => return super::net::address_flags(a),
            0x8004_667e => 0x5421,
            0x4004_667f => 0x541b,
            0x2000_6601 => 0x5451,
            0x2000_6602 => 0x5450,
            0x4004_7473 => 0x5411,
            0x4008_7468 => 0x5413,
            0x8008_7467 => 0x5414,
            0x4004_7477 => 0x540f,
            0x8004_7476 => 0x5410,
            0x2000_7461 => 0x540e,
            0x2000_7471 => 0x5422,
            _ => {
                crate::placeholder!("ioctl {:#x} is not written yet", r as u32);
                return fail(25);
            }
        };
        c::ioctl(f, l, a)
    }

    fn tcgetattr(f: c_int, o: usize) -> c_int {
        let mut list = [0u32; 16];
        let result = c::tcgetattr(f, &mut list);
        if result != 0 {
            return result;
        }
        std::ptr::write_bytes(o as *mut u8, 0, 72);
        let cc = list.as_ptr() as usize + 17;
        for (k, t) in [IFLAG, OFLAG, CFLAG, LFLAG].iter().enumerate() {
            write_at(o + k * 8, bits(list[k] as u64, t, true));
        }
        for i in 0..20 {
            write_at(o + 32 + i, 0xffu8);
        }
        for (m, x) in CC {
            write_at(o + 32 + m, read_at::<u8>(cc + x));
        }
        write_at(o + 56, [38400u64; 2]);
        0
    }

    fn tcsetattr(f: c_int, w: c_int, o: usize) -> c_int {
        let mut list = [0u32; 16];
        let result = c::tcgetattr(f, &mut list);
        if result != 0 {
            return result;
        }
        let cc = list.as_mut_ptr() as usize + 17;
        for (k, t) in [IFLAG, OFLAG, CFLAG, LFLAG].iter().enumerate() {
            let known: u64 = t.iter().fold(0, |a, x| a | x.1);
            list[k] = list[k] & !(known as u32) | bits(read_at(o + k * 8), t, false) as u32;
        }
        for (m, x) in CC {
            write_at(cc + x, read_at::<u8>(o + 32 + m));
        }
        c::tcsetattr(f, w & 3, &list)
    }

    fn cfmakeraw(o: usize) {
        let and = |k: usize, m: u64, s: u64| write_at(o + k * 8, read_at::<u64>(o + k * 8) & !m | s);
        and(0, 0x7ff | 0x2000, 1);
        and(1, 1, 0);
        and(3, 0x8000_0000 | 0x5fb, 0);
        and(2, 0x1300, 0xb00);
        write_at(o + 48, [1u8, 0]);
    }

    fn cfsetspeed(o: usize, s: u64) -> c_int {
        write_at(o + 56, [s; 2]);
        0
    }

    fn cfgetispeed(o: usize) -> u64 {
        read_at(o + 56)
    }

    fn cfgetospeed(o: usize) -> u64 {
        read_at(o + 64)
    }

    fn getrlimit(r: c_int, o: *mut [u64; 2]) -> c_int {
        let Some(l) = limit(r) else { return fail(22) };
        let error = c::getrlimit(l, o);
        if error == 0 {
            for v in &mut *o {
                *v = (*v).min(i64::MAX as u64);
            }
        }
        error
    }

    fn setrlimit(r: c_int, o: *const [u64; 2]) -> c_int {
        let Some(l) = limit(r) else { return fail(22) };
        let v = (*o).map(|v| if v >= i64::MAX as u64 { u64::MAX } else { v });
        c::setrlimit(l, &v)
    }

    fn getenv(n: *const u8) -> usize {
        if std::ffi::CStr::from_ptr(n as *const _) == c"HOME" {
            home()
        } else {
            c::getenv(n)
        }
    }

    fn getpwuid_r(u: u32, p: usize, b: usize, n: usize, r: *mut usize) -> c_int {
        #[cfg(target_os = "freebsd")]
        return native_passwd(p, r, |out, result| libc::getpwuid_r(u, out, b as *mut _, n, result));
        #[cfg(target_os = "linux")]
        {
        let (mut list, mut q) = ([0; 6], 0);
        let error = c::getpwuid_r(u, &mut list, b, n, &mut q);
        *r = 0;
        if error == 0 && q != 0 {
            put_passwd(&list, p);
            *r = p;
        }
        system::to_mac(error)
        }

    }

    fn getpwnam_r(u: *const u8, p: usize, b: usize, n: usize, r: *mut usize) -> c_int {
        #[cfg(target_os = "freebsd")]
        return native_passwd(p, r, |out, result| libc::getpwnam_r(u.cast(), out, b as *mut _, n, result));
        #[cfg(target_os = "linux")]
        {
        let (mut list, mut q) = ([0; 6], 0);
        let error = c::getpwnam_r(u, &mut list, b, n, &mut q);
        *r = 0;
        if error == 0 && q != 0 {
            put_passwd(&list, p);
            *r = p;
        }
        system::to_mac(error)
        }

    }

    fn getpwuid(u: u32) -> usize {
        let b = passwd_buffer();
        let mut r = 0;
        getpwuid_r(u, b, b + 80, 4000, &mut r);
        r
    }

    fn getpwnam(u: *const u8) -> usize {
        let b = passwd_buffer();
        let mut r = 0;
        getpwnam_r(u, b, b + 80, 4000, &mut r);
        r
    }

    fn getxattr(p: *const u8, n: *const u8, v: usize, s: usize, o: u32, f: c_int) -> isize {
        let name = attr(n);
        no_attr(if f & 1 != 0 {
            c::lgetxattr(p, name.as_ptr() as *const u8, v, s)
        } else {
            c::getxattr(p, name.as_ptr() as *const u8, v, s)
        })
    }

    fn fgetxattr(p: c_int, n: *const u8, v: usize, s: usize, o: u32, f: c_int) -> isize {
        let n = attr(n);
        no_attr(c::fgetxattr(p, n.as_ptr() as *const u8, v, s))
    }

    fn setxattr(p: *const u8, n: *const u8, v: usize, s: usize, o: u32, f: c_int) -> c_int {
        let name = attr(n);
        let n = name.as_ptr() as *const u8;
        no_attr(if f & 1 != 0 {
            c::lsetxattr(p, n, v, s, f >> 1 & 3)
        } else {
            c::setxattr(p, n, v, s, f >> 1 & 3)
        } as isize) as c_int
    }

    fn fsetxattr(d: c_int, n: *const u8, v: usize, s: usize, o: u32, f: c_int) -> c_int {
        let n = attr(n);
        no_attr(c::fsetxattr(d, n.as_ptr() as *const u8, v, s, f >> 1 & 3) as isize) as c_int
    }

    fn removexattr(p: *const u8, n: *const u8, f: c_int) -> c_int {
        let name = attr(n);
        let n = name.as_ptr() as *const u8;
        no_attr(if f & 1 != 0 {
            c::lremovexattr(p, n)
        } else {
            c::removexattr(p, n)
        } as isize) as c_int
    }

    fn fremovexattr(d: c_int, n: *const u8, f: c_int) -> c_int {
        let n = attr(n);
        no_attr(c::fremovexattr(d, n.as_ptr() as *const u8) as isize) as c_int
    }

    fn listxattr(p: *const u8, b: *mut u8, n: usize, f: c_int) -> isize {
        let mut bytes = vec![0u8; 65536];
        #[cfg(target_os = "linux")]
        let result = c::listxattr(p, bytes.as_mut_ptr(), bytes.len());
        #[cfg(target_os = "freebsd")]
        let result = c::listxattr(p, bytes.as_mut_ptr(), bytes.len(), f & 1 != 0);
        if result < 0 {
            return result;
        }
        let out: Vec<u8> = bytes[..result as usize]
            .split_inclusive(|x| *x == 0)
            .filter_map(|x| x.strip_prefix(b"user."))
            .flatten()
            .copied()
            .collect();
        if b.is_null() || n == 0 {
            return out.len() as isize;
        }
        if n < out.len() {
            return fail(34) as isize;
        }
        std::ptr::copy_nonoverlapping(out.as_ptr(), b, out.len());
        out.len() as isize
    }

    fn msync(a: usize, n: usize, f: c_int) -> c_int {
        c::msync(a, n, f & 3 | if f & 0x10 != 0 { 4 } else { 0 })
    }

    fn mlock(a: usize, n: usize) -> c_int {
        c::mlock(a, n)
    }

    fn sem_open(n: *const u8, f: c_int, m: u32, v: u32) -> usize {
        let r = c::sem_open(n, system::open_flags(f & 0xa00), m, v);
        if r == 0 {
            usize::MAX
        } else {
            r
        }
    }

    fn shm_open(n: *const u8, f: c_int, m: u32) -> c_int {
        c::shm_open(n, system::open_flags(f), m)
    }

    fn shm_unlink(n: *const u8) -> c_int {
        c::shm_unlink(n)
    }

    fn gettimeofday(t: *mut [i64; 2], z: usize) -> c_int {
        if t.is_null() {
            return 0;
        }
        c::gettimeofday(t, z)
    }

    fn sys_icache_invalidate(a: usize, n: usize) {
        mac::cpu::code_changed(a, n)
    }

    fn sys_dcache_flush(a: usize, n: usize) {}

    fn __darwin_check_fd_set_overflow(n: c_int, s: usize, any: c_int) -> c_int {
        (n >= 0 && (n < 1024 || any != 0)) as c_int
    }

    fn posix_openpt(f: c_int) -> c_int {
        crate::mac::ext::openat(
            -100,
            c"/dev/ptmx".as_ptr(),
            crate::mac::system::open_flags(f),
        )
    }

    fn malloc_default_zone() -> usize {
        let z = zone();
        ZONES.lock().unwrap().first().copied().unwrap_or(z)
    }

    fn malloc_default_purgeable_zone() -> usize {
        zone()
    }

    fn malloc_create_zone(n: usize, f: u32) -> usize {
        zone()
    }

    fn malloc_destroy_zone(z: usize) {}

    fn malloc_zone_register(z: usize) {
        ZONES.lock().unwrap().push(z);
    }

    fn malloc_zone_unregister(z: usize) {
        let mut zones = ZONES.lock().unwrap();
        if let Some(k) = zones.iter().position(|x| *x == z) {
            zones.swap_remove(k);
        }
    }

    fn malloc_get_all_zones(t: u32, r: usize, o: *mut usize, n: *mut u32) -> c_int {
        static L: AtomicUsize = AtomicUsize::new(0);
        let zones = ZONES.lock().unwrap().clone();
        *n = zones.len() as u32;
        let p = zones.leak().as_ptr() as usize;
        L.store(p, Relaxed);
        *o = p;
        0
    }

    fn malloc_zone_malloc(z: usize, n: usize) -> usize {
        mac::malloc(n)
    }

    fn malloc_zone_calloc(z: usize, n: usize, m: usize) -> usize {
        let Some(k) = n.checked_mul(m) else { return 0 };
        let pointer = mac::malloc(k);
        if pointer != 0 {
            std::ptr::write_bytes(pointer as *mut u8, 0, k);
        }
        pointer
    }

    fn malloc_zone_valloc(z: usize, n: usize) -> usize {
        mac::aligned(sys::page_size(), n)
    }

    fn malloc_zone_memalign(z: usize, a: usize, n: usize) -> usize {
        mac::aligned(a, n)
    }

    fn malloc_zone_realloc(z: usize, p: usize, n: usize) -> usize {
        mac::realloc(p, n)
    }

    fn malloc_zone_free(z: usize, p: usize) {
        mac::free(p)
    }

    fn malloc_zone_batch_malloc(z: usize, s: usize, o: *mut usize, n: u32) -> u32 {
        for i in 0..n {
            *o.add(i as usize) = mac::malloc(s);
        }
        n
    }

    fn malloc_zone_batch_free(z: usize, o: *mut usize, n: u32) {
        for i in 0..n {
            mac::free(*o.add(i as usize));
        }
    }

    fn malloc_zone_from_ptr(p: usize) -> usize {
        if p == 0 {
            0
        } else {
            malloc_default_zone()
        }
    }

    fn malloc_zone_check(z: usize) -> bool {
        true
    }

    fn malloc_zone_print(z: usize, v: bool) {}

    fn malloc_zone_print_ptr_info(p: usize) {}

    fn malloc_zone_log(z: usize, a: usize) {}

    fn malloc_zone_pressure_relief(z: usize, n: usize) -> usize {
        0
    }

    fn malloc_get_zone_name(z: usize) -> usize {
        if z == 0 {
            0
        } else {
            read_at(z + 72)
        }
    }

    fn malloc_set_zone_name(z: usize, n: *const u8) {
        if z != 0 {
            write_at(z + 72, CString::new(astr(n)).unwrap().into_raw() as usize);
        }
    }

    fn malloc_size(p: usize) -> usize {
        if p == 0 {
            0
        } else {
            sys::malloc_usable_size(p as *mut _)
        }
    }

    fn malloc_good_size(n: usize) -> usize {
        (n.max(1) + 15) & !15
    }

    fn malloc_jumpstart(n: usize) {}

    fn malloc_printf(f: usize) {}

    fn _malloc_fork_prepare() {}

    fn _malloc_fork_parent() {}

    fn _malloc_fork_child() {}

    fn aligned_alloc(a: usize, n: usize) -> usize {
        sys::aligned_alloc(a.max(16), (n + a.max(16) - 1) & !(a.max(16) - 1)) as usize
    }

    fn valloc(n: usize) -> usize {
        sys::aligned_alloc(sys::page_size(), sys::whole_pages(n)) as usize
    }

    fn vfree(p: usize) {
        sys::free(p as *mut _)
    }

    fn reallocf(p: usize, n: usize) -> usize {
        let r = mac::realloc(p, n);
        if r == 0 && n != 0 {
            mac::free(p);
        }
        r
    }
}

static ZONES: Mutex<Vec<usize>> = Mutex::new(Vec::new());

fn zone() -> usize {
    static Z: OnceLock<usize> = OnceLock::new();
    *Z.get_or_init(|| {
        unsafe extern "C" fn size(_: usize, p: usize) -> usize {
            malloc_size(p)
        }

        unsafe extern "C" fn zone_malloc(_: usize, n: usize) -> usize {
            sys::malloc(n) as usize
        }

        unsafe extern "C" fn zone_calloc(_: usize, n: usize, k: usize) -> usize {
            sys::calloc(n, k) as usize
        }

        unsafe extern "C" fn zone_valloc(_: usize, n: usize) -> usize {
            valloc(n)
        }

        unsafe extern "C" fn zone_free(_: usize, p: usize) {
            sys::free(p as *mut _)
        }

        unsafe extern "C" fn zone_realloc(_: usize, p: usize, n: usize) -> usize {
            sys::realloc(p as *mut _, n) as usize
        }

        unsafe extern "C" fn zone_aligned(_: usize, a: usize, n: usize) -> usize {
            aligned_alloc(a, n)
        }

        unsafe extern "C" fn zone_free_sized(_: usize, p: usize, _: usize) {
            sys::free(p as *mut _)
        }
        let z = Box::leak(Box::new([
            0,
            0,
            size as *const () as usize,
            zone_malloc as *const () as usize,
            zone_calloc as *const () as usize,
            zone_valloc as *const () as usize,
            zone_free as *const () as usize,
            zone_realloc as *const () as usize,
            malloc_destroy_zone as *const () as usize,
            c"DefaultMallocZone".as_ptr() as usize,
            malloc_zone_batch_malloc as *const () as usize,
            malloc_zone_batch_free as *const () as usize,
            0,
            8,
            zone_aligned as *const () as usize,
            zone_free_sized as *const () as usize,
            malloc_zone_pressure_relief as *const () as usize,
            0,
        ]))
        .as_ptr() as usize;
        ZONES.lock().unwrap().insert(0, z);
        z
    })
}

#[cfg(target_os = "freebsd")]
unsafe fn native_passwd(
    out: usize,
    result: *mut usize,
    lookup: impl FnOnce(*mut libc::passwd, *mut *mut libc::passwd) -> c_int,
) -> c_int {
    let mut buffer = std::mem::MaybeUninit::uninit();
    let mut found = std::ptr::null_mut();
    let error = lookup(buffer.as_mut_ptr(), &mut found);
    *result = 0;
    if error == 0 && !found.is_null() {
        let p = buffer.assume_init();
        write_at(out, p.pw_name as usize);
        write_at(out + 8, p.pw_passwd as usize);
        write_at(out + 16, [p.pw_uid, p.pw_gid]);
        write_at(out + 24, p.pw_change as i64);
        write_at(out + 32, p.pw_class as usize);
        write_at(out + 40, p.pw_gecos as usize);
        let directory = if p.pw_uid == libc::getuid() {
            home()
        } else {
            p.pw_dir as usize
        };
        write_at(out + 48, directory);
        write_at(out + 56, p.pw_shell as usize);
        write_at(out + 64, p.pw_expire as i64);
        write_at(out + 72, p.pw_fields);
        *result = out;
    }
    system::to_mac(error)
}

unsafe fn passwd_buffer() -> usize {
    thread_local! {
        static B: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    }
    if B.get() == 0 {
        B.set(sys::calloc(1, 4096) as usize);
    }
    B.get()
}

unsafe fn unique(map: &mut HashMap<&'static str, usize>) {
    let names: Vec<&'static str> = map
        .keys()
        .copied()
        .filter(|name| {
            name.contains("malloc_")
                || matches!(
                    *name,
                    "aligned_alloc"
                        | "valloc"
                        | "vfree"
                        | "reallocf"
                        | "strdup"
                        | "strndup"
                        | "realpath"
                        | "realpath$DARWIN_EXTSN"
                )
        })
        .collect();
    let mut code = mac::cpu::Code::new();
    for name in names {
        let function = map[name];
        map.insert(name, code.add(mac::cpu::stubs::jump(function)));
    }
}

pub fn more(map: &mut HashMap<&'static str, usize>) {
    zone();
    unsafe {
        unique(map);
    }
    for (name, f) in [
        ("statfs$INODE64", mac_statfs as *const () as usize),
        ("fstatfs$INODE64", mac_fstatfs as *const () as usize),
        ("readdir_r$INODE64", readdir_r as *const () as usize),
        ("scandir$INODE64", scandir as *const () as usize),
        ("alphasort$INODE64", alphasort as *const () as usize),
        ("close$NOCANCEL", close as *const () as usize),
    ] {
        map.insert(name, f);
    }
    let _ = put_stat;
}
