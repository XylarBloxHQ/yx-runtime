use crate::order::*;
use std::collections::HashMap;
use std::ffi::c_int;
use std::sync::atomic::AtomicBool;
use std::sync::OnceLock;

use crate::mac::net::far;
use crate::mac::system::{fail, to_mac};
use crate::sys;
use crate::util::*;

mod c {
    use std::ffi::c_int;

    extern "C" {
        pub fn socket(d: c_int, t: c_int, p: c_int) -> c_int;
        pub fn socketpair(d: c_int, t: c_int, p: c_int, o: *mut c_int) -> c_int;
        pub fn bind(f: c_int, a: usize, n: u32) -> c_int;
        pub fn connect(f: c_int, a: usize, n: u32) -> c_int;
        pub fn accept4(f: c_int, a: usize, n: *mut u32, g: c_int) -> c_int;
        pub fn getsockname(f: c_int, a: usize, n: *mut u32) -> c_int;
        pub fn getpeername(f: c_int, a: usize, n: *mut u32) -> c_int;
        pub fn sendto(f: c_int, b: usize, n: usize, g: c_int, a: usize, l: u32) -> isize;
        pub fn recvfrom(f: c_int, b: usize, n: usize, g: c_int, a: usize, l: *mut u32) -> isize;
        pub fn getsockopt(f: c_int, l: c_int, o: c_int, v: usize, n: *mut u32) -> c_int;
        pub fn setsockopt(f: c_int, l: c_int, o: c_int, v: usize, n: u32) -> c_int;
        pub fn ioctl(f: c_int, r: usize, a: usize) -> c_int;
        pub fn fcntl(f: c_int, c: c_int, ...) -> c_int;
        pub fn getaddrinfo(n: *const u8, s: *const u8, h: *const Info, o: *mut *mut Info) -> c_int;
        pub fn freeaddrinfo(i: *mut Info);
        pub fn gai_strerror(e: c_int) -> usize;

        pub fn getnameinfo(
            a: usize,
            l: u32,
            h: usize,
            hn: u32,
            s: usize,
            sn: u32,
            f: c_int,
        ) -> c_int;

        pub fn getifaddrs(o: *mut usize) -> c_int;
        pub fn freeifaddrs(p: usize);
        pub fn inet_ntop(f: c_int, a: usize, b: usize, n: u32) -> usize;
        pub fn inet_pton(f: c_int, s: *const u8, o: usize) -> c_int;
        pub fn select(n: c_int, r: usize, w: usize, e: usize, t: *mut [i64; 2]) -> c_int;
        pub fn sendfile(o: c_int, i: c_int, off: *mut i64, n: usize) -> isize;
        pub fn gethostbyname2(n: *const u8, f: c_int) -> usize;
    }

    #[repr(C)]
    pub struct Info {
        pub flags: c_int,
        pub family: c_int,
        pub kind: c_int,
        pub proto: c_int,
        pub len: u32,
        #[cfg(target_os = "linux")]
        pub addr: usize,
        pub name: usize,
        #[cfg(target_os = "freebsd")]
        pub addr: usize,
        pub next: *mut Info,
    }
}

type Buf = [u64; 18];

#[cfg(target_os = "linux")]
const IPV6: i32 = 10;
#[cfg(target_os = "freebsd")]
const IPV6: i32 = libc::AF_INET6;
#[cfg(target_os = "linux")]
const SOCKET: i32 = 1;
#[cfg(target_os = "freebsd")]
const SOCKET: i32 = libc::SOL_SOCKET;

pub(crate) unsafe fn host_family(address: usize) -> i32 {
    #[cfg(target_os = "linux")]
    return read_at::<u16>(address) as i32;
    #[cfg(target_os = "freebsd")]
    return read_at::<u8>(address + 1) as i32;
}

fn family_in(f: i32) -> i32 {
    match f {
        30 => IPV6,
        0..=2 => f,
        _ => -1,
    }
}

fn family_out(f: i32) -> i32 {
    match f {
        IPV6 => 30,
        #[cfg(target_os = "linux")]
        17 => 18,
        f => f,
    }
}

unsafe fn addr_in(pointer: usize, count: u32, buffer: &mut Buf) -> (usize, u32) {
    if pointer == 0 || count < 2 {
        return (0, 0);
    }
    let n = count.min(110);
    let q = buffer.as_mut_ptr() as usize;
    std::ptr::copy_nonoverlapping(pointer as *const u8, q as *mut u8, n as usize);
    let f = family_in(read_at::<u8>(pointer + 1) as i32);
    let n = if f == IPV6 { n.min(28) } else { n };
    #[cfg(target_os = "linux")]
    write_at(q, f as u16);
    #[cfg(target_os = "freebsd")]
    write_at(q, [n as u8, f as u8]);
    (q, n)
}

unsafe fn write_addr(q: usize, count: u32, pointer: usize, cap: usize) {
    if q == 0 || pointer == 0 || count < 2 || cap < 2 {
        return;
    }
    let f = family_out(host_family(q));
    std::ptr::copy_nonoverlapping(
        q as *const u8,
        pointer as *mut u8,
        (count as usize).min(cap),
    );
    write_at(pointer, count as u8);
    write_at(pointer + 1, f as u8);
}

unsafe fn addr_out(buffer: &Buf, count: u32, p: usize, np: *mut u32) {
    if p == 0 || np.is_null() {
        return;
    }
    write_addr(buffer.as_ptr() as usize, count, p, *np as usize);
    *np = count;
}

#[cfg(target_os = "linux")]
const MSG: &[(i32, i32)] = &[
    (1, 1),
    (2, 2),
    (4, 4),
    (8, 0x80),
    (0x10, 0x20),
    (0x20, 8),
    (0x40, 0x100),
    (0x80, 0x40),
    (0x8_0000, 0x4000),
];

#[cfg(target_os = "freebsd")]
const MSG: &[(i32, i32)] = &[
    (1, libc::MSG_OOB),
    (2, libc::MSG_PEEK),
    (4, libc::MSG_DONTROUTE),
    (8, libc::MSG_EOR),
    (0x10, libc::MSG_TRUNC),
    (0x20, libc::MSG_CTRUNC),
    (0x40, libc::MSG_WAITALL),
    (0x80, libc::MSG_DONTWAIT),
    (0x8_0000, libc::MSG_NOSIGNAL),
];

fn msg_in(flags: i32) -> i32 {
    MSG.iter()
        .filter(|x| flags & x.0 != 0)
        .map(|x| x.1)
        .sum::<i32>()
}

fn msg_out(f: i32) -> i32 {
    MSG.iter().filter(|x| f & x.1 != 0).map(|x| x.0).sum()
}

#[cfg(target_os = "freebsd")]
fn option(level: i32, option: i32) -> Option<(i32, i32)> {
    match (level, option) {
        (0xffff, 0x1022 | 0x1082 | 0x1104 | 0x1116) => Some((-2, 0)),
        (0xffff, 0x1080) => Some((SOCKET, libc::SO_LINGER)),
        (0xffff, 0x400) => Some((SOCKET, libc::SO_TIMESTAMP)),
        (0xffff, n) => Some((SOCKET, n)),
        (41, 61) => Some((41, libc::IPV6_RECVPKTINFO)),
        (41, 62) => Some((41, libc::IPV6_RECVHOPLIMIT)),
        (0 | 6 | 17 | 41, n) => Some((level, n)),
        _ => None,
    }
}

#[cfg(target_os = "linux")]
fn option(l: i32, o: i32) -> Option<(i32, i32)> {
    let find = |to: i32, t: &[(i32, i32)]| {
        t.iter().find(|x| x.0 == o).map(|x| {
            if x.1 == -2 {
                (-2, 0)
            } else if x.1 >= 1000 {
                (1, x.1 - 1000)
            } else {
                (to, x.1)
            }
        })
    };
    match l {
        0xffff => find(
            1,
            &[
                (1, 1),
                (2, 30),
                (4, 2),
                (8, 9),
                (0x10, 5),
                (0x20, 6),
                (0x40, -2),
                (0x80, 13),
                (0x1080, 13),
                (0x100, 10),
                (0x200, 15),
                (0x400, 29),
                (0x1001, 7),
                (0x1002, 8),
                (0x1003, 19),
                (0x1004, 18),
                (0x1005, 21),
                (0x1006, 20),
                (0x1007, 4),
                (0x1008, 3),
                (0x1022, -2),
                (0x1082, -2),
                (0x1104, -2),
                (0x1116, -2),
            ],
        ),
        0 => find(
            0,
            &[
                (1, 4),
                (2, 3),
                (3, 1),
                (4, 2),
                (5, 6),
                (6, 7),
                (7, 8),
                (8, 7),
                (9, 32),
                (10, 33),
                (11, 34),
                (12, 35),
                (13, 36),
                (20, 8),
                (24, 12),
                (25, 1062),
                (26, 8),
                (27, 13),
                (28, 10),
                (70, 39),
                (71, 40),
                (72, 38),
                (73, 37),
            ],
        ),
        41 => find(
            41,
            &[
                (4, 16),
                (9, 17),
                (10, 18),
                (11, 19),
                (12, 20),
                (13, 21),
                (27, 26),
                (35, 66),
                (36, 67),
                (37, 51),
                (46, 50),
                (47, 52),
                (61, 49),
                (62, 62),
                (125, 1062),
            ],
        ),
        6 => find(
            6,
            &[
                (1, 1),
                (2, 2),
                (4, 3),
                (0x10, 4),
                (0x20, -2),
                (0x101, 5),
                (0x102, 6),
                (0x103, -2),
                (0x104, -2),
                (0x105, 23),
                (0x201, 25),
            ],
        ),
        17 => find(17, &[(1, 11)]),
        _ => None,
    }
}

unsafe fn urgent(s: c_int, family: c_int) {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if !*ON.get_or_init(|| std::env::var("YX_MARK").as_deref() != Ok("off")) {
        return;
    }
    let value = 0x80i32;
    c::setsockopt(
        s,
        0,
        if cfg!(target_os = "freebsd") { 3 } else { 1 },
        &raw const value as usize,
        4,
    );
    if family == IPV6 {
        c::setsockopt(
            s,
            41,
            if cfg!(target_os = "freebsd") { 61 } else { 67 },
            &raw const value as usize,
            4,
        );
    }
}

static ONLY_ADDR: AtomicBool = AtomicBool::new(false);

#[cfg(target_os = "freebsd")]
fn breaks_receiving(_level: i32, _option: i32) -> bool {
    false
}

#[cfg(target_os = "linux")]
fn breaks_receiving(level: i32, option: i32) -> bool {
    const TIME_TO_LIVE: (i32, i32) = (0, 12);
    const PACKET_INFO_6: (i32, i32) = (41, 49);
    const HOP_LIMIT_6: (i32, i32) = (41, 51);
    [TIME_TO_LIVE, PACKET_INFO_6, HOP_LIMIT_6].contains(&(level, option))
        && sys::freebsd().is_some()
}

const CTL: &[((i32, i32), (i32, i32))] = &[
    ((0xffff, 1), (1, 1)),
    ((0xffff, 2), (1, 29)),
    ((0, 26), (0, 8)),
    ((0, 27), (0, 1)),
    ((0, 3), (0, 1)),
    ((0, 24), (0, 2)),
    ((0, 4), (0, 2)),
    ((41, 46), (41, 50)),
    ((41, 47), (41, 52)),
    ((41, 36), (41, 67)),
];

unsafe fn ctl_in(p: usize, count: usize, o: &mut Vec<u64>) -> usize {
    let (mut a, mut at) = (0, 0);
    while a + 12 <= count {
        let l = read_at::<u32>(p + a) as usize;
        if l < 12 || a + l > count {
            break;
        }
        let k: (i32, i32) = read_at(p + a + 4);
        let ctl = CTL.iter().find(|c| c.0 == k).map_or(k, |c| c.1);
        let need = 16 + (l - 12);
        o.resize((at + (need + 7)) / 8 + 1, 0);
        let q = o.as_mut_ptr() as usize + at;
        write_at(q, need);
        write_at(q + 8, ctl);
        std::ptr::copy_nonoverlapping((p + a + 12) as *const u8, (q + 16) as *mut u8, l - 12);
        at += (need + 7) & !7;
        a += (l + 3) & !3;
    }
    at
}

unsafe fn ctl_out(p: usize, count: usize, o: usize, cap: usize) -> (usize, bool) {
    let (mut a, mut at) = (0, 0);
    while a + 16 <= count {
        let l: usize = read_at(p + a);
        if l < 16 {
            break;
        }
        let mut k: (i32, i32) = read_at(p + a + 8);
        let (mut from, mut m) = (p + a + 16, l - 16);
        if k == (0, 8) && ONLY_ADDR.load(Relaxed) {
            k = (0, 7);
            from += 8;
            m = 4;
        } else if let Some(c) = CTL.iter().find(|c| c.1 == k) {
            k = c.0;
        }
        if at + 12 + m > cap {
            return (at, true);
        }
        write_at(o + at, (12 + m) as u32);
        write_at(o + at + 4, k);
        std::ptr::copy_nonoverlapping(from as *const u8, (o + at + 12) as *mut u8, m);
        at += (12 + m + 3) & !3;
        a += (l + 7) & !7;
    }
    (at.min(cap), false)
}

#[cfg(target_os = "linux")]
const AI: &[(i32, i32)] = &[
    (1, 1),
    (2, 2),
    (4, 4),
    (0x100, 0x10),
    (0x400, 0x20),
    (0x200, 8),
    (0x800, 8),
    (0x1000, 0x400),
];

#[cfg(target_os = "freebsd")]
const AI: &[(i32, i32)] = &[
    (1, libc::AI_PASSIVE),
    (2, libc::AI_CANONNAME),
    (4, libc::AI_NUMERICHOST),
    (0x100, libc::AI_ALL),
    (0x200, libc::AI_V4MAPPED),
    (0x400, libc::AI_ADDRCONFIG),
    (0x800, libc::AI_V4MAPPED),
    (0x1000, libc::AI_NUMERICSERV),
];

#[cfg(target_os = "freebsd")]
const EAI: &[(i32, i32)] = &[];

#[cfg(target_os = "linux")]
const EAI: &[(i32, i32)] = &[
    (1, -9),
    (2, -3),
    (3, -1),
    (4, -4),
    (5, -6),
    (6, -10),
    (7, -5),
    (8, -2),
    (9, -8),
    (10, -7),
    (11, -11),
    (14, -12),
];

#[cfg(target_os = "freebsd")]
fn eai(e: i32) -> i32 {
    e
}

#[cfg(target_os = "linux")]
fn eai(e: i32) -> i32 {
    if e == 0 {
        0
    } else {
        EAI.iter().find(|x| x.1 == e).map_or(4, |x| x.0)
    }
}

pub unsafe fn address_flags(address: usize) -> c_int {
    let ip = u128::from_be_bytes(read_at(address + 24));
    let name = astr(address as *const u8);
    let list = read_file("/proc/net/if_inet6".into());
    let Some(flags) = list.lines().find_map(|line| {
        let w: Vec<&str> = line.split_whitespace().collect();
        (w.len() == 6 && w[5] == name && u128::from_str_radix(w[0], 16) == Ok(ip))
            .then(|| u32::from_str_radix(w[4], 16).unwrap_or(0))
    }) else {
        return fail(49);
    };

    write_at(
        address + 16,
        [(1, 0x80), (0x40, 2), (8, 4), (0x20, 0x10)]
            .iter()
            .filter(|x| flags & x.0 != 0)
            .map(|x| x.1)
            .sum::<u32>()
            | if flags & 0x80 == 0 { 0x40 } else { 0 },
    );
    0
}

unsafe fn first(m: usize) -> (usize, usize) {
    let v: usize = read_at(m + 16);
    if v == 0 || read_at::<i32>(m + 24) < 1 {
        (0, 0)
    } else {
        (read_at(v), read_at(v + 8))
    }
}

unsafe fn read_file(p: String) -> String {
    std::fs::read_to_string(p).unwrap_or_default().trim().into()
}

crate::apis_c! {

    fn socket(d: c_int, t: c_int, p: c_int) -> c_int {
        let family = family_in(d);
        if family < 0 {
            return fail(47);
        }
        let s = c::socket(family, t, p);
        if s >= 0 && t & 15 == 2 && d != 1 {
            let n = 1i32 << 20;
            c::setsockopt(s, SOCKET, if cfg!(target_os = "freebsd") { 0x1002 } else { 8 }, &raw const n as usize, 4);
            urgent(s, family);
        }
        s
    }

    fn socketpair(d: c_int, t: c_int, p: c_int, o: *mut c_int) -> c_int {
        let family = family_in(d);
        if family < 0 {
            return fail(47);
        }
        c::socketpair(family, t, p, o)
    }

    fn bind(f: c_int, a: usize, n: u32) -> c_int {
        let mut b = [0; 18];
        let (a, n) = addr_in(a, n, &mut b);
        c::bind(f, a, n)
    }

    fn connect(f: c_int, a: usize, n: u32) -> c_int {
        let mut b = [0; 18];
        let (a, n) = addr_in(a, n, &mut b);
        let (mut t, mut l) = (0i32, 4);
        c::getsockopt(f, SOCKET, if cfg!(target_os = "freebsd") { 0x1008 } else { 3 }, &raw mut t as usize, &mut l);
        far::tie(f, if t == 2 { a } else { 0 });
        c::connect(f, a, n)
    }

    fn connectx(
        f: c_int,
        e: usize,
        id: u32,
        flags: u32,
        iov: *const [usize; 2],
        n: u32,
        len: *mut usize,
        conn: *mut u32,
    ) -> c_int {
        let (src, dst): (usize, usize) = (read_at(e + 8), read_at(e + 24));
        if dst == 0 {
            return fail(22);
        }
        if src != 0 && bind(f, src, read_at(e + 16)) != 0 {
            return -1;
        }
        if !conn.is_null() {
            *conn = 1;
        }
        let result = connect(f, dst, read_at(e + 32));
        if result == 0 && n > 0 && !iov.is_null() {
            extern "C" {
                fn writev(f: c_int, v: *const [usize; 2], n: c_int) -> isize;
            }
            let w = writev(f, iov, n as c_int);
            if !len.is_null() {
                *len = w.max(0) as usize;
            }
        } else if !len.is_null() {
            *len = 0;
        }
        result
    }

    fn disconnectx(f: c_int, a: u32, b: u32) -> c_int {
        let none = [0u64; 2];
        c::connect(f, none.as_ptr() as usize, 16)
    }

    fn accept(f: c_int, a: usize, n: *mut u32) -> c_int {
        let mut b = [0; 18];
        let mut l = 144;
        let g = if c::fcntl(f, 3) & 0x800 != 0 {
            0x800
        } else {
            0
        };
        let result = c::accept4(f, b.as_mut_ptr() as usize, &mut l, g);
        if result >= 0 {
            addr_out(&b, l, a, n);
        }
        result
    }

    fn getsockname(f: c_int, a: usize, n: *mut u32) -> c_int {
        let mut b = [0; 18];
        let mut l = 144;
        let result = c::getsockname(f, b.as_mut_ptr() as usize, &mut l);
        if result == 0 {
            addr_out(&b, l, a, n);
        }
        result
    }

    fn getpeername(f: c_int, a: usize, n: *mut u32) -> c_int {
        let mut b = [0; 18];
        let mut l = 144;
        let result = c::getpeername(f, b.as_mut_ptr() as usize, &mut l);
        if result == 0 {
            addr_out(&b, l, a, n);
        }
        result
    }

    fn send(f: c_int, p: usize, n: usize, g: c_int) -> isize {
        c::sendto(f, p, n, msg_in(g), 0, 0)
    }

    fn sendto(f: c_int, p: usize, n: usize, g: c_int, a: usize, l: u32) -> isize {
        let mut b = [0; 18];
        let (a, l) = addr_in(a, l, &mut b);
        let result = c::sendto(f, p, n, msg_in(g), a, l);
        if result > 0 && a != 0 {
            far::sent(f, a, p, result as usize);
        }
        result
    }

    fn recv(f: c_int, p: usize, n: usize, g: c_int) -> isize {
        let result = c::recvfrom(f, p, n, msg_in(g), 0, std::ptr::null_mut());
        if result > 0 {
            far::heard(f);
        }
        result
    }

    fn recvfrom(f: c_int, p: usize, n: usize, g: c_int, a: usize, l: *mut u32) -> isize {
        if a == 0 {
            return recv(f, p, n, g);
        }
        let mut b = [0; 18];
        let mut k = 144;
        let result = c::recvfrom(f, p, n, msg_in(g), b.as_mut_ptr() as usize, &mut k);
        if result >= 0 {
            if result > 0 && k > 0 {
                far::got(b.as_ptr() as usize, p, result as usize);
            }
            addr_out(&b, k, a, l);
        }
        result
    }

    fn sendmsg(f: c_int, m: usize, g: c_int) -> isize {
        let mut b = [0; 18];
        let (a, number) = addr_in(read_at(m), read_at(m + 8), &mut b);
        let mut list = vec![];
        let (cp, cn) = (read_at::<usize>(m + 32), read_at::<u32>(m + 40) as usize);
        let cl = if cp != 0 && cn > 0 {
            ctl_in(cp, cn, &mut list)
        } else {
            0
        };
        let result = sys::sendmsg(
            f,
            &sys::MsgHdr {
                name: a,
                namelen: number,
                iov: read_at(m + 16),
                iovlen: read_at::<i32>(m + 24) as usize,
                ctl: if cl > 0 {
                    list.as_mut_ptr() as *mut _
                } else {
                    std::ptr::null_mut()
                },
                ctllen: cl,
                flags: 0,
            },
            msg_in(g),
        );
        if result > 0 {
            let (d, n) = first(m);
            far::sent(f, a, d, n.min(result as usize));
        }
        result
    }

    fn recvmsg(f: c_int, m: usize, g: c_int) -> isize {
        let mut b = [0u64; 18];
        let (name, cp, cn) = (
            read_at::<usize>(m),
            read_at::<usize>(m + 32),
            read_at::<u32>(m + 40) as usize,
        );
        let mut list = [0u64; 512];
        let mut h = sys::MsgHdr {
            name: if name != 0 {
                b.as_mut_ptr() as usize
            } else {
                0
            },
            namelen: if name != 0 { 144 } else { 0 },
            iov: read_at(m + 16),
            iovlen: read_at::<i32>(m + 24) as usize,
            ctl: if cp != 0 {
                list.as_mut_ptr() as *mut _
            } else {
                std::ptr::null_mut()
            },
            ctllen: if cp != 0 { (cn * 2).min(4096) } else { 0 },
            flags: 0,
        };
        let result = sys::recvmsg(f, &mut h, msg_in(g));
        if result < 0 {
            return result;
        }
        if name != 0 && h.namelen > 0 && result > 0 {
            let (d, n) = first(m);
            far::got(b.as_ptr() as usize, d, n.min(result as usize));
        } else if result > 0 {
            far::heard(f);
        }
        if name != 0 {
            addr_out(&b, h.namelen, name, (m + 8) as *mut u32);
        }
        let mut fl = msg_out(h.flags);
        if cp != 0 {
            let (n, cut) = ctl_out(list.as_ptr() as usize, h.ctllen, cp, cn);
            write_at(m + 40, n as u32);
            if cut {
                fl |= 0x20;
            }
        }
        write_at(m + 44, fl);
        result
    }

    fn setsockopt(f: c_int, l: c_int, o: c_int, v: usize, n: u32) -> c_int {
        if (l, o) == (0xffff, 0x1022) {
            extern "C" {
                fn signal(s: c_int, h: usize) -> usize;
            }

            static S: std::sync::Once = std::sync::Once::new();
            S.call_once(|| {
                if !super::signal::has(13) {
                    signal(13, 1);
                }
            });
            return 0;
        }
        let Some((ll, lo)) = option(l, o) else {
            return fail(42);
        };
        if ll == -2 {
            return 0;
        }
        if breaks_receiving(ll, lo) {
            return fail(42);
        }
        if (l, o) == (0, 7) {
            ONLY_ADDR.store(true, Relaxed);
        }
        match (l, o) {
            (0xffff, 0x1005 | 0x1006) if n >= 16 => {
                let t = [read_at::<i64>(v), read_at::<i32>(v + 8) as i64];
                c::setsockopt(f, ll, lo, t.as_ptr() as usize, 16)
            }
            (0, 28) => {
                let d: i32 = if read_at::<i32>(v) != 0 { 2 } else { 0 };
                c::setsockopt(f, ll, lo, &d as *const i32 as usize, 4)
            }
            (0, 70..=73) => {
                let a: [u32; 3] = read_at(v);
                let b = [a[0], a[2], a[1]];
                c::setsockopt(f, ll, lo, b.as_ptr() as usize, 12)
            }
            _ => c::setsockopt(f, ll, lo, v, n),
        }
    }

    fn getsockopt(f: c_int, l: c_int, o: c_int, v: usize, n: *mut u32) -> c_int {
        if (l, o) == (0xffff, 0x1020) || (l, o) == (0xffff, 0x1024) {
            return c::ioctl(f, if o == 0x1020 { 0x541b } else { 0x5411 }, v);
        }
        let Some((ll, lo)) = option(l, o) else {
            return fail(42);
        };
        if ll == -2 {
            if *n >= 4 {
                write_at(v, 0i32);
                *n = 4;
            }
            return 0;
        }
        let result = c::getsockopt(f, ll, lo, v, n);
        if result == 0 && l == 0xffff && *n >= 4 {
            match o {
                0x1007 => write_at(v, to_mac(read_at(v))),
                0x1001 | 0x1002 if sys::freebsd().is_none() => write_at(v, read_at::<i32>(v) / 2),
                _ => {}
            }
        }
        if result == 0 && (l, o) == (0, 28) {
            write_at(v, (read_at::<i32>(v) == 2) as i32);
        }
        result
    }

    fn poll(p: usize, n: u32, ms: c_int) -> c_int {
        for i in 0..n as usize {
            let a = p + i * 8 + 4;
            let e: i16 = read_at(a);
            if e & 0x100 != 0 {
                write_at(a, e & !0x100 | 0x200);
            }
        }
        let result = sys::wait_for_files(p as *mut _, n as usize, ms);
        for i in 0..n as usize {
            let a = p + i * 8 + 4;
            let e: [i16; 2] = read_at(a);
            if (e[0] | e[1]) & 0x300 != 0 {
                write_at(
                    a,
                    e.map(|e| {
                        e & !0x300
                            | if e & 0x200 != 0 { 0x100 } else { 0 }
                            | if e & 0x100 != 0 { 4 } else { 0 }
                    }),
                );
            }
        }
        result
    }

    fn select(n: c_int, r: usize, w: usize, e: usize, t: *const [i64; 2]) -> c_int {
        let mut l = t.as_ref().map(|t| [t[0], t[1] as i32 as i64]);
        c::select(n, r, w, e, l.as_mut().map_or(std::ptr::null_mut(), |t| t))
    }

    fn sendfile(f: c_int, s: c_int, off: i64, len: *mut i64, h: *const usize, g: c_int) -> c_int {
        let want = *len;
        *len = 0;
        let mut o = off;

        extern "C" {
            fn writev(f: c_int, v: *const [usize; 2], n: c_int) -> isize;
        }
        if !h.is_null() && *h != 0 && *h.add(1) as i32 > 0 {
            let result = writev(s, *h as *const _, *h.add(1) as i32);
            if result < 0 {
                return -1;
            }
            *len += result as i64;
        }
        let mut done = 0;
        while want == 0 || done < want {
            let result = c::sendfile(
                s,
                f,
                &mut o,
                if want == 0 {
                    1 << 30
                } else {
                    (want - done) as usize
                },
            );
            if result < 0 {
                return -1;
            }
            if result == 0 {
                break;
            }
            done += result as i64;
            *len += result as i64;
        }
        if !h.is_null() && *h.add(2) != 0 && *h.add(3) as i32 > 0 {
            let result = writev(s, *h.add(2) as *const _, *h.add(3) as i32);
            if result < 0 {
                return -1;
            }
            *len += result as i64;
        }
        0
    }

    fn inet_ntop(f: c_int, a: usize, b: usize, n: u32) -> usize {
        c::inet_ntop(family_in(f), a, b, n)
    }

    fn inet_pton(f: c_int, s: *const u8, o: usize) -> c_int {
        c::inet_pton(family_in(f), s, o)
    }

    fn getaddrinfo(n: *const u8, s: *const u8, h: usize, o: *mut usize) -> c_int {
        let hint = (h != 0).then(|| {
            let f: [i32; 4] = read_at(h);
            c::Info {
                flags: AI
                    .iter()
                    .filter(|x| f[0] & x.0 != 0)
                    .fold(0, |a, x| a | x.1),
                family: family_in(f[1]),
                kind: f[2],
                proto: f[3],
                len: 0,
                addr: 0,
                name: 0,
                next: std::ptr::null_mut(),
            }
        });
        let mut info = std::ptr::null_mut();
        let error = c::getaddrinfo(n, s, hint.as_ref().map_or(std::ptr::null(), |h| h), &mut info);
        if error != 0 {
            return eai(error);
        }
        let mut last = o;
        *o = 0;
        let mut p = info;
        while !p.is_null() {
            let i = &*p;
            let name = if i.name != 0 {
                astr(i.name as *const u8)
            } else {
                String::new()
            };
            let a = sys::calloc(1, 192 + name.len() + 1) as usize;
            let f = AI
                .iter()
                .filter(|x| i.flags & x.1 != 0)
                .fold(0, |a, x| a | x.0);
            write_at(a, [f, family_out(i.family), i.kind, i.proto]);
            write_at(a + 16, i.len);
            if i.name != 0 {
                put_ansi(&name, (a + 192) as *mut u8, name.len() as u32 + 1);
                write_at(a + 24, a + 192);
            }
            write_addr(i.addr, i.len, a + 48, 128);
            write_at(a + 32, a + 48);
            *last = a;
            last = (a + 40) as *mut usize;
            p = i.next;
        }
        c::freeaddrinfo(info);
        0
    }

    fn freeaddrinfo(p: usize) {
        let mut pointer = p;
        while pointer != 0 {
            let n: usize = read_at(pointer + 40);
            sys::free(pointer as *mut _);
            pointer = n;
        }
    }

    fn gai_strerror(e: c_int) -> usize {
        c::gai_strerror(EAI.iter().find(|x| x.0 == e).map_or(e, |x| x.1))
    }

    fn getnameinfo(a: usize, l: u32, h: usize, hn: u32, s: usize, sn: u32, flags: c_int) -> c_int {
        let mut b = [0; 18];
        let (a, l) = addr_in(a, l, &mut b);
        eai(c::getnameinfo(
            a,
            l,
            h,
            hn,
            s,
            sn,
            if cfg!(target_os = "freebsd") { flags & 31 } else { [(1, 4), (2, 1), (4, 8), (8, 2), (16, 16)]
                .iter()
                .filter(|x| flags & x.0 != 0)
                .map(|x| x.1)
                .sum() },
        ))
    }

    fn gethostbyname2(n: *const u8, f: c_int) -> usize {
        let r = c::gethostbyname2(n, family_in(f));
        if r != 0 && read_at::<i32>(r + 16) == 10 {
            write_at(r + 16, 30i32);
        }
        r
    }

    fn getifaddrs(o: *mut usize) -> c_int {
        let mut l = 0;
        if c::getifaddrs(&mut l) != 0 {
            return -1;
        }
        let mut last = o;
        *o = 0;
        let mut p = l;
        while p != 0 {
            let (name, fl, addr, mask, dst, data): (usize, u32, usize, usize, usize, usize) = (
                read_at(p + 8),
                read_at(p + 16),
                read_at(p + 24),
                read_at(p + 32),
                read_at(p + 40),
                read_at(p + 48),
            );
            let next: usize = read_at(p);
            let f = if addr == 0 { 0 } else { read_at::<u16>(addr) as i32 };
            let n = astr(name as *const u8);
            if matches!(f, 2 | 10 | 17) {
                let address = sys::calloc(1, 512) as usize;
                let mut at = address + 56;
                put_ansi(&n[..n.len().min(15)], at as *mut u8, 16);
                write_at(address + 8, at);
                at += 16;
                write_at(
                    address + 16,
                    fl & 0x3ff | if fl & 0x1000 != 0 { 0x8000 } else { 0 },
                );
                if f == 17 {
                    let (k, m) = (n.len().min(15), (read_at::<u8>(addr + 11) as usize).min(8));
                    let ty: u8 = match read_at::<u16>(addr + 8) {
                        1 => 6,
                        772 => 24,
                        _ => 1,
                    };
                    write_at(at, [(8 + k + m).max(20) as u8, 18]);
                    write_at(at + 2, read_at::<i32>(addr + 4) as u16);
                    write_at(at + 4, [ty, k as u8, m as u8, 0]);
                    std::ptr::copy_nonoverlapping(name as *const u8, (at + 8) as *mut u8, k);
                    std::ptr::copy_nonoverlapping(
                        (addr + 12) as *const u8,
                        (at + 8 + k) as *mut u8,
                        m,
                    );
                    write_at(address + 24, at);
                    at += 40;
                    let num = |f: &str| {
                        read_file(format!("/sys/class/net/{n}/{f}"))
                            .parse::<u32>()
                            .unwrap_or(0)
                    };
                    write_at(at, [ty, 0, 0, m as u8, if m > 0 { 14 } else { 0 }]);
                    write_at(at + 8, num("mtu"));
                    write_at(at + 16, num("speed").min(4000) * 1_000_000);
                    if data != 0 {
                        let d: [u32; 10] = read_at(data);
                        write_at(at + 20, [d[0], d[4], d[1], d[5], d[9], d[2], d[3], d[8]]);
                    }
                    write_at(address + 48, at);
                } else {
                    for (k, x) in [(24, addr), (32, mask), (40, dst)] {
                        if x != 0 && matches!(read_at::<u16>(x), 2 | 10) {
                            write_addr(x, if read_at::<u16>(x) == 2 { 16 } else { 28 }, at, 28);
                            write_at(address + k, at);
                            at += 32;
                        }
                    }
                }
                *last = address;
                last = address as *mut usize;
            }
            p = next;
        }
        c::freeifaddrs(l);
        0
    }

    fn freeifaddrs(p: usize) {
        let mut pointer = p;
        while pointer != 0 {
            let n: usize = read_at(pointer);
            sys::free(pointer as *mut _);
            pointer = n;
        }
    }

    fn res_9_ninit(r: usize) -> c_int {
        std::ptr::write_bytes(r as *mut u8, 0, 552);
        write_at(r, [5i32, 2]);
        write_at(r + 8, 0x2c1u64);
        let file: Vec<std::net::Ipv4Addr> = read_file("/etc/resolv.conf".into())
            .lines()
            .filter_map(|l| l.trim().strip_prefix("nameserver")?.trim().parse().ok())
            .take(3)
            .collect();
        write_at(r + 16, file.len() as i32);
        for (i, a) in file.iter().enumerate() {
            write_at(r + 20 + i * 16, [16u8, 2, 0, 53]);
            write_at(r + 24 + i * 16, a.octets());
        }
        write_at(r + 392, 1u32);
        0
    }

    fn res_9_init() -> c_int {
        res_9_ninit(res())
    }

    fn res_9_nclose(r: usize) {}

    fn res_9_ndestroy(r: usize) {}

    fn res_9_close() {}

    fn audit_token_to_pid(t: Token) -> c_int {
        t.0[5] as c_int
    }

    fn audit_token_to_euid(t: Token) -> u32 {
        t.0[1]
    }
}

#[repr(C)]
pub struct Token(pub [u32; 8]);

fn res() -> usize {
    static R: OnceLock<usize> = OnceLock::new();
    *R.get_or_init(|| unsafe { sys::calloc(1, 1024) as usize })
}

pub fn more(map: &mut HashMap<&'static str, usize>) {
    map.insert("_res", res());
    for n in ["select$1050", "select$DARWIN_EXTSN", "select$NOCANCEL"] {
        map.insert(n, select as *const () as usize);
    }
}
