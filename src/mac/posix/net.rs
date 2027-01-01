use crate::order::*;
use std::borrow::Cow;
use std::collections::HashMap;
use std::ffi::c_int;
use std::sync::atomic::AtomicBool;
use std::sync::OnceLock;

use crate::mac::host::{self, LookUp, Wanted};
use crate::mac::net::far;
use crate::mac::system::{fail, to_mac};
use crate::sys;
use crate::util::*;

mod c {
    use std::ffi::c_int;

    use crate::mac::host::LookUp;

    extern "C" {
        pub fn socket(d: c_int, t: c_int, p: c_int) -> c_int;
        pub fn socketpair(d: c_int, t: c_int, p: c_int, o: *mut c_int) -> c_int;
        pub fn bind(f: c_int, a: usize, n: u32) -> c_int;
        pub fn connect(f: c_int, a: usize, n: u32) -> c_int;
        pub fn getsockname(f: c_int, a: usize, n: *mut u32) -> c_int;
        pub fn getpeername(f: c_int, a: usize, n: *mut u32) -> c_int;
        pub fn sendto(f: c_int, b: usize, n: usize, g: c_int, a: usize, l: u32) -> isize;
        pub fn recvfrom(f: c_int, b: usize, n: usize, g: c_int, a: usize, l: *mut u32) -> isize;
        pub fn getsockopt(f: c_int, l: c_int, o: c_int, v: usize, n: *mut u32) -> c_int;
        pub fn setsockopt(f: c_int, l: c_int, o: c_int, v: usize, n: u32) -> c_int;
        pub fn getaddrinfo(
            n: *const u8,
            s: *const u8,
            h: *const LookUp,
            o: *mut *mut LookUp,
        ) -> c_int;
        pub fn freeaddrinfo(i: *mut LookUp);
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
        pub fn gethostbyname2(n: *const u8, f: c_int) -> usize;
    }
}

const INTERNET: i32 = 2;
const WITHOUT_A_SIGNAL: i32 = 0x1022;

type Buf = [u64; 18];

unsafe fn addr_in(pointer: usize, count: u32, buffer: &mut Buf) -> (usize, u32) {
    if pointer == 0 {
        return (0, 0);
    }
    let n = count.min(110);
    let q = buffer.as_mut_ptr() as usize;
    std::ptr::copy_nonoverlapping(pointer as *const u8, q as *mut u8, n as usize);
    let f = host::family_from_mac(read_at::<u8>(pointer + 1) as i32);
    let n = if f == host::INTERNET_6 { n.min(28) } else { n };
    host::put_family(q, n, f);
    (q, n)
}

unsafe fn write_addr(q: usize, count: u32, pointer: usize, cap: usize) {
    if count < 2 || cap < 2 {
        return;
    }
    let f = host::family_to_mac(host::family_of(q));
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

unsafe fn urgent(s: c_int, family: c_int) {
    static ON: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    if !*ON.get_or_init(|| std::env::var("YX_MARK").as_deref() != Ok("off")) {
        return;
    }
    host::mark_as_urgent(s, family == host::INTERNET_6);
}

static ONLY_ADDR: AtomicBool = AtomicBool::new(false);

const FULL_PACKET_INFO: (i32, i32) = (0, 26);
const OWN_ADDRESS: (i32, i32) = (0, 7);

unsafe fn ctl_in(p: usize, count: usize, o: &mut Vec<u64>) -> usize {
    let (mut a, mut at) = (0, 0);
    while a + 12 <= count {
        let l = read_at::<u32>(p + a) as usize;
        if l < 12 || a + l > count {
            break;
        }
        let k: (i32, i32) = read_at(p + a + 4);
        let content = std::slice::from_raw_parts((p + a + 12) as *const u8, l - 12);
        let (k, content) = if k == FULL_PACKET_INFO && l == 24 {
            let (k, words) = host::packet_info_to_send(read_at(p + a + 12));
            let bytes = words.iter().flat_map(|word| word.to_ne_bytes()).collect();
            (k, Cow::Owned(bytes))
        } else {
            (host::attached_from_mac(k), Cow::Borrowed(content))
        };
        let need = 16 + content.len();
        o.resize((at + (need + 7)) / 8 + 1, 0);
        let q = o.as_mut_ptr() as usize + at;
        host::put_head(q, need, k);
        std::ptr::copy_nonoverlapping(content.as_ptr(), (q + 16) as *mut u8, content.len());
        at += (need + 7) & !7;
        a += (l + 3) & !3;
    }
    at
}

unsafe fn ctl_out(p: usize, count: usize, o: usize, cap: usize) -> (usize, bool) {
    let (mut a, mut at) = (0, 0);
    while a + 16 <= count {
        let (l, own_kind) = host::head(p + a);
        if l < 16 {
            break;
        }
        let (mut from, mut m) = (p + a + 16, l - 16);
        let mut k = host::attached_to_mac(own_kind);
        let info = host::packet_info(own_kind, from);
        if let Some(info) = &info {
            let only_the_address = ONLY_ADDR.load(Relaxed);
            (k, from, m) = if only_the_address {
                (OWN_ADDRESS, &raw const info[2] as usize, 4)
            } else {
                (FULL_PACKET_INFO, info.as_ptr() as usize, 12)
            };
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

fn eai(e: i32) -> i32 {
    if e == 0 {
        0
    } else {
        host::first(e, host::LOOK_UP_ERRORS).unwrap_or(4)
    }
}

pub unsafe fn address_flags(address: usize) -> c_int {
    let ip = u128::from_be_bytes(read_at(address + 24));
    let name = astr(address as *const u8);
    match host::flags_of_address(&name, ip) {
        Some(flags) => {
            write_at(address + 16, flags);
            0
        }
        None => fail(49),
    }
}

fn ignore_broken_pipes() {
    extern "C" {
        fn signal(s: c_int, h: usize) -> usize;
    }
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| unsafe {
        if !super::signal::has(13) {
            signal(13, 1);
        }
    });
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
        let family = host::family_from_mac(d);
        if family < 0 {
            return fail(47);
        }
        let s = c::socket(family, t, p);
        if s >= 0 && t & 15 == 2 && d != 1 {
            let n = 1i32 << 20;
            c::setsockopt(s, host::SOCKET_LEVEL, host::RECEIVE_BUFFER, &raw const n as usize, 4);
            urgent(s, family);
        }
        s
    }

    fn socketpair(d: c_int, t: c_int, p: c_int, o: *mut c_int) -> c_int {
        let family = host::family_from_mac(d);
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
        c::getsockopt(
            f,
            host::SOCKET_LEVEL,
            host::KIND_OF_THE_SOCKET,
            &raw mut t as usize,
            &mut l,
        );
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
        host::disconnect(f)
    }

    fn accept(f: c_int, a: usize, n: *mut u32) -> c_int {
        let mut b = [0; 18];
        let mut l = 144;
        let result = host::accept(f, b.as_mut_ptr() as usize, &mut l);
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
        c::sendto(f, p, n, host::message_flags(g), 0, 0)
    }

    fn sendto(f: c_int, p: usize, n: usize, g: c_int, a: usize, l: u32) -> isize {
        let mut b = [0; 18];
        let (a, l) = addr_in(a, l, &mut b);
        let result = c::sendto(f, p, n, host::message_flags(g), a, l);
        if result > 0 && a != 0 {
            far::sent(f, a, p, result as usize);
        }
        result
    }

    fn recv(f: c_int, p: usize, n: usize, g: c_int) -> isize {
        let result = c::recvfrom(f, p, n, host::message_flags(g), 0, std::ptr::null_mut());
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
        let result = c::recvfrom(f, p, n, host::message_flags(g), b.as_mut_ptr() as usize, &mut k);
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
                iovlen: read_at::<i32>(m + 24) as _,
                ctl: if cl > 0 {
                    list.as_mut_ptr() as *mut _
                } else {
                    std::ptr::null_mut()
                },
                ctllen: cl as _,
                flags: 0,
            },
            host::message_flags(g),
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
            iovlen: read_at::<i32>(m + 24) as _,
            ctl: if cp != 0 {
                list.as_mut_ptr() as *mut _
            } else {
                std::ptr::null_mut()
            },
            ctllen: if cp != 0 { (cn * 2).min(4096) as _ } else { 0 },
            flags: 0,
        };
        let result = sys::recvmsg(f, &mut h, host::message_flags(g));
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
        let mut fl = host::message_flags_to_mac(h.flags);
        if cp != 0 {
            let (n, cut) = ctl_out(list.as_ptr() as usize, h.ctllen as usize, cp, cn);
            write_at(m + 40, n as u32);
            if cut {
                fl |= 0x20;
            }
        }
        write_at(m + 44, fl);
        result
    }

    fn setsockopt(f: c_int, l: c_int, o: c_int, v: usize, n: u32) -> c_int {
        let (ll, lo) = match host::socket_option(l, o) {
            Some(Wanted::Option(level, option)) => (level, option),
            Some(Wanted::Ignored) => {
                if (l, o) == (0xffff, WITHOUT_A_SIGNAL) {
                    ignore_broken_pipes();
                }
                return 0;
            }
            None => return fail(42),
        };
        if (l, o) == (0, 7) {
            ONLY_ADDR.store(true, Relaxed);
        }
        match (l, o) {
            (0xffff, 0x1005 | 0x1006) if n >= 16 => {
                let t = [read_at::<i64>(v), read_at::<i32>(v + 8) as i64];
                c::setsockopt(f, ll, lo, t.as_ptr() as usize, 16)
            }
            (0, 28) => {
                let d: i32 = if read_at::<i32>(v) != 0 { host::NEVER_CUT } else { 0 };
                c::setsockopt(f, ll, lo, &d as *const i32 as usize, 4)
            }
            (0, 70..=73) => {
                let b = host::source_membership(read_at(v));
                c::setsockopt(f, ll, lo, b.as_ptr() as usize, 12)
            }
            _ => c::setsockopt(f, ll, lo, v, n),
        }
    }

    fn getsockopt(f: c_int, l: c_int, o: c_int, v: usize, n: *mut u32) -> c_int {
        if (l, o) == (0xffff, 0x1020) || (l, o) == (0xffff, 0x1024) {
            write_at(v, if o == 0x1020 { sys::bytes_to_read(f) } else { sys::bytes_not_sent(f) });
            return 0;
        }
        let (ll, lo) = match host::socket_option(l, o) {
            Some(Wanted::Option(level, option)) => (level, option),
            Some(Wanted::Ignored) => {
                if *n >= 4 {
                    write_at(v, 0i32);
                    *n = 4;
                }
                return 0;
            }
            None => return fail(42),
        };
        let result = c::getsockopt(f, ll, lo, v, n);
        if result == 0 && l == 0xffff && *n >= 4 {
            match o {
                0x1007 => write_at(v, to_mac(read_at(v))),
                0x1001 | 0x1002 if host::doubles_buffers() => write_at(v, read_at::<i32>(v) / 2),
                _ => {}
            }
        }
        if result == 0 && (l, o) == (0, 28) {
            write_at(v, (read_at::<i32>(v) == host::NEVER_CUT) as i32);
        }
        result
    }

    fn poll(p: usize, n: u32, ms: c_int) -> c_int {
        for i in 0..n as usize {
            let a = p + i * 8 + 4;
            write_at(a, host::poll_flags(read_at(a)));
        }
        let result = sys::wait_for_files(p as *mut _, n as usize, ms);
        for i in 0..n as usize {
            let a = p + i * 8 + 4;
            let flags: [i16; 2] = read_at(a);
            write_at(a, flags.map(host::poll_flags_to_mac));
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
            let left = if want == 0 { 0 } else { want - done };
            let result = host::send_part(s, f, &mut o, left);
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
        c::inet_ntop(host::family_from_mac(f), a, b, n)
    }

    fn inet_pton(f: c_int, s: *const u8, o: usize) -> c_int {
        c::inet_pton(host::family_from_mac(f), s, o)
    }

    fn getaddrinfo(n: *const u8, s: *const u8, h: usize, o: *mut usize) -> c_int {
        let hint = (h != 0).then(|| {
            let f: [i32; 4] = read_at(h);
            LookUp {
                flags: host::translated(f[0], host::LOOK_UP_FLAGS),
                family: host::family_from_mac(f[1]),
                kind: f[2],
                protocol: f[3],
                size: 0,
                address: 0,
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
            let f = host::translated_back(i.flags, host::LOOK_UP_FLAGS);
            write_at(a, [f, host::family_to_mac(i.family), i.kind, i.protocol]);
            write_at(a + 16, i.size);
            if i.name != 0 {
                put_ansi(&name, (a + 192) as *mut u8, name.len() as u32 + 1);
                write_at(a + 24, a + 192);
            }
            write_addr(i.address, i.size, a + 48, 128);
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
        c::gai_strerror(host::second(e, host::LOOK_UP_ERRORS).unwrap_or(e))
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
            host::translated(flags, host::NAME_FLAGS),
        ))
    }

    fn gethostbyname2(n: *const u8, f: c_int) -> usize {
        let r = c::gethostbyname2(n, host::family_from_mac(f));
        if r != 0 && read_at::<i32>(r + 16) == host::INTERNET_6 {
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
            let f = if addr == 0 { 0 } else { host::family_of(addr) };
            let n = astr(name as *const u8);
            if [INTERNET, host::INTERNET_6, host::HARDWARE].contains(&f) {
                let address = sys::calloc(1, 512) as usize;
                let mut at = address + 56;
                put_ansi(&n[..n.len().min(15)], at as *mut u8, 16);
                write_at(address + 8, at);
                at += 16;
                write_at(address + 16, host::card_flags(fl));
                if f == host::HARDWARE {
                    let card = host::card(&n, addr, data);
                    let (k, m) = (n.len().min(15), card.address.len());
                    write_at(at, [(8 + k + m).max(20) as u8, 18]);
                    write_at(at + 2, card.index);
                    write_at(at + 4, [card.kind, k as u8, m as u8, 0]);
                    std::ptr::copy_nonoverlapping(name as *const u8, (at + 8) as *mut u8, k);
                    std::ptr::copy_nonoverlapping(
                        card.address.as_ptr(),
                        (at + 8 + k) as *mut u8,
                        m,
                    );
                    write_at(address + 24, at);
                    at += 40;
                    write_at(at, [card.kind, 0, 0, m as u8, if m > 0 { 14 } else { 0 }]);
                    write_at(at + 8, card.largest_packet);
                    write_at(at + 16, card.bits_a_second);
                    write_at(at + 20, card.counts);
                    write_at(address + 48, at);
                } else {
                    for (k, x) in [(24, addr), (32, mask), (40, dst)] {
                        let family = if x == 0 { 0 } else { host::family_of(x) };
                        if family == f || family == INTERNET {
                            write_addr(x, if family == INTERNET { 16 } else { 28 }, at, 28);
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
