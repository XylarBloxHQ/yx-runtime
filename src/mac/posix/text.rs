use crate::order::*;
use std::collections::HashMap;
use std::ffi::c_int;
use std::sync::atomic::AtomicBool;
use std::sync::{Mutex, OnceLock};

use crate::mac::cpu::arguments::{printing, reading};
use crate::mac::system::{fail, give};
use crate::mac::{self, dispatch};
use crate::sys;
use crate::util::*;

mod c {
    use std::ffi::c_int;

    extern "C" {
        pub fn fopen(p: *const u8, m: *const u8) -> usize;
        pub fn freopen(p: *const u8, m: *const u8, f: usize) -> usize;
        pub fn fdopen(d: c_int, m: *const u8) -> usize;
        pub fn popen(p: *const u8, m: *const u8) -> usize;
        pub fn pclose(f: usize) -> c_int;
        pub fn tmpfile() -> usize;
        pub fn fclose(f: usize) -> c_int;
        pub fn fflush(f: usize) -> c_int;
        pub fn fileno(f: usize) -> c_int;
        pub fn fread(p: usize, s: usize, n: usize, f: usize) -> usize;
        pub fn fwrite(p: usize, s: usize, n: usize, f: usize) -> usize;
        pub fn fgets(p: usize, n: c_int, f: usize) -> usize;
        pub fn fputs(p: usize, f: usize) -> c_int;
        pub fn fgetc(f: usize) -> c_int;
        pub fn fputc(c: c_int, f: usize) -> c_int;
        pub fn ungetc(c: c_int, f: usize) -> c_int;
        pub fn fseeko(f: usize, o: i64, w: c_int) -> c_int;
        pub fn ftello(f: usize) -> i64;
        pub fn rewind(f: usize);
        pub fn setvbuf(f: usize, b: usize, m: c_int, n: usize) -> c_int;
        pub fn feof(f: usize) -> c_int;
        pub fn ferror(f: usize) -> c_int;
        pub fn clearerr(f: usize);
        pub fn vfprintf(f: usize, t: *const u8, v: usize) -> c_int;
        pub fn vfscanf(f: usize, t: *const u8, v: usize) -> c_int;
        pub fn flockfile(f: usize);
        pub fn funlockfile(f: usize);
        pub fn ftrylockfile(f: usize) -> c_int;
        pub fn vasprintf(o: *mut usize, t: *const u8, v: usize) -> c_int;
        pub fn vsscanf(s: *const u8, t: *const u8, v: usize) -> c_int;
        pub fn vsnprintf(b: usize, n: usize, t: *const u8, v: usize) -> c_int;
        pub fn strerror(e: c_int) -> usize;
        pub fn setlocale(c: c_int, n: *const u8) -> usize;
        pub fn srandom(s: u32);

        #[cfg_attr(target_os = "freebsd", link_name = "__stdinp")]
        pub static stdin: usize;
        #[cfg_attr(target_os = "freebsd", link_name = "__stdoutp")]
        pub static stdout: usize;
        #[cfg_attr(target_os = "freebsd", link_name = "__stderrp")]
        pub static stderr: usize;
    }
}

const REAL: usize = 200;

unsafe fn real(f: usize) -> usize {
    if f == 0 {
        0
    } else {
        read_at(f + REAL)
    }
}

unsafe fn wrap(r: usize) -> usize {
    if r == 0 {
        return 0;
    }
    let f = sys::calloc(1, 256) as usize;
    write_at(f + REAL, r);
    write_at(f + 18, c::fileno(r) as i16);
    f
}

unsafe fn standard(i: usize) -> usize {
    static F: OnceLock<[usize; 3]> = OnceLock::new();
    F.get_or_init(|| [wrap(c::stdin), wrap(c::stdout), wrap(c::stderr)])[i]
}

unsafe fn drop_file(f: usize) {
    if (0..3).any(|i| standard(i) == f) {
        return;
    }
    sys::free(read_at::<usize>(f + 208) as *mut _);
    sys::free(f as *mut _);
}

const RUNES: [u32; 9] = [
    0x100, 0x200, 0x400, 0x800, 0x1000, 0x2000, 0x4000, 0x8000, 0x10000,
];

fn runes(k: u32) -> u32 {
    let [a, cn, d, g, l, p, s, u, x] = RUNES;
    let Some(letter) = char::from_u32(k) else {
        return 0;
    };
    let c = |b: bool, v: u32| if b { v } else { 0 };
    if k < 128 {
        let byte = k as u8;
        return c(byte.is_ascii_alphabetic(), a)
            | c(byte.is_ascii_control(), cn)
            | c(byte.is_ascii_digit(), d)
            | c(byte.is_ascii_graphic(), g)
            | c(byte.is_ascii_lowercase(), l)
            | c(byte.is_ascii_punctuation(), p)
            | c(matches!(byte, 9..=13 | 32), s)
            | c(byte.is_ascii_uppercase(), u)
            | c(byte.is_ascii_hexdigit(), x)
            | c(matches!(byte, 9 | 32), 0x20000)
            | c((32..127).contains(&byte), 0x40000 | 0x4000_0000)
            | letter.to_digit(16).unwrap_or(0);
    }
    if !UTF8.load(Relaxed) {
        return 0;
    }
    let v = !letter.is_control() && !letter.is_whitespace();
    c(letter.is_alphabetic(), a)
        | c(letter.is_control(), cn)
        | c(v, g | 0x40000)
        | c(letter.is_lowercase(), l)
        | c(v && !letter.is_alphanumeric(), p)
        | c(letter.is_whitespace(), s)
        | c(letter.is_uppercase(), u)
}

fn case(k: c_int, up: bool) -> c_int {
    let Some(letter) = char::from_u32(k as u32) else {
        return k;
    };
    if k > 127 && !UTF8.load(Relaxed) {
        return k;
    }
    let one = |mut i: Box<dyn Iterator<Item = char>>| {
        let f = i.next();
        if i.next().is_some() {
            None
        } else {
            f
        }
    };
    one(if up {
        Box::new(letter.to_uppercase())
    } else {
        Box::new(letter.to_lowercase())
    })
    .map_or(k, |c| c as c_int)
}

fn rune_table() -> usize {
    static T: OnceLock<usize> = OnceLock::new();
    *T.get_or_init(|| unsafe {
        let pointer = sys::calloc(1, 3400) as usize;
        std::ptr::copy_nonoverlapping(b"RuneMagANONE".as_ptr(), pointer as *mut u8, 12);
        write_at(pointer + 56, 0xfffdu32);
        for k in 0..256u32 {
            let o = k as usize * 4;
            let a = k < 128;
            write_at(pointer + 60 + o, if a { runes(k) } else { 0 });
            write_at(
                pointer + 1084 + o,
                if a { case(k as i32, false) } else { k as i32 },
            );
            write_at(
                pointer + 2108 + o,
                if a { case(k as i32, true) } else { k as i32 },
            );
        }
        pointer
    })
}

static UTF8: AtomicBool = AtomicBool::new(false);

pub fn log_on() -> bool {
    static L: OnceLock<bool> = OnceLock::new();
    *L.get_or_init(|| std::env::var_os("YX_LOG").is_some())
}

fn log_object() -> usize {
    static O: OnceLock<usize> = OnceLock::new();
    *O.get_or_init(|| dispatch::forever("OS_os_log", [0usize; 2]))
}

crate::apis_c! {
    fn fopen(p: *const u8, m: *const u8) -> usize {
        wrap(c::fopen(p, m))
    }

    fn freopen(p: *const u8, m: *const u8, f: usize) -> usize {
        let freopen = c::freopen(p, m, real(f));
        if freopen == 0 {
            return 0;
        }
        write_at(f + REAL, freopen);
        write_at(f + 18, c::fileno(freopen) as i16);
        f
    }

    fn fdopen(d: c_int, m: *const u8) -> usize {
        wrap(c::fdopen(d, m))
    }

    fn popen(p: *const u8, m: *const u8) -> usize {
        wrap(c::popen(p, m))
    }

    fn tmpfile() -> usize {
        wrap(c::tmpfile())
    }

    fn pclose(f: usize) -> c_int {
        let result = c::pclose(real(f));
        drop_file(f);
        if result > 0 {
            super::signal::status(result)
        } else {
            result
        }
    }

    fn fclose(f: usize) -> c_int {
        let r = c::fclose(real(f));
        drop_file(f);
        r
    }

    fn fflush(f: usize) -> c_int {
        c::fflush(real(f))
    }

    fn fileno(f: usize) -> c_int {
        c::fileno(real(f))
    }

    fn fread(p: usize, s: usize, n: usize, f: usize) -> usize {
        c::fread(p, s, n, real(f))
    }

    fn fwrite(p: usize, s: usize, n: usize, f: usize) -> usize {
        c::fwrite(p, s, n, real(f))
    }

    fn fgets(p: usize, n: c_int, f: usize) -> usize {
        c::fgets(p, n, real(f))
    }

    fn fputs(p: usize, f: usize) -> c_int {
        c::fputs(p, real(f))
    }

    fn fgetc(f: usize) -> c_int {
        c::fgetc(real(f))
    }

    fn getc(f: usize) -> c_int {
        c::fgetc(real(f))
    }

    fn getc_unlocked(f: usize) -> c_int {
        c::fgetc(real(f))
    }

    fn fputc(k: c_int, f: usize) -> c_int {
        c::fputc(k, real(f))
    }

    fn putc(k: c_int, f: usize) -> c_int {
        c::fputc(k, real(f))
    }

    fn putc_unlocked(k: c_int, f: usize) -> c_int {
        c::fputc(k, real(f))
    }

    fn ungetc(k: c_int, f: usize) -> c_int {
        c::ungetc(k, real(f))
    }

    fn __srget(f: usize) -> c_int {
        write_at(f + 8, 0i32);
        c::fgetc(real(f))
    }

    fn __swbuf(k: c_int, f: usize) -> c_int {
        write_at(f + 12, 0i32);
        c::fputc(k, real(f))
    }

    fn fseek(f: usize, o: i64, w: c_int) -> c_int {
        c::fseeko(real(f), o, w)
    }

    fn fseeko(f: usize, o: i64, w: c_int) -> c_int {
        c::fseeko(real(f), o, w)
    }

    fn ftell(f: usize) -> i64 {
        c::ftello(real(f))
    }

    fn ftello(f: usize) -> i64 {
        c::ftello(real(f))
    }

    fn fgetpos(f: usize, o: *mut i64) -> c_int {
        let t = c::ftello(real(f));
        if t < 0 {
            return -1;
        }
        *o = t;
        0
    }

    fn fsetpos(f: usize, o: *const i64) -> c_int {
        c::fseeko(real(f), *o, 0)
    }

    fn rewind(f: usize) {
        c::rewind(real(f))
    }

    fn setvbuf(f: usize, b: usize, m: c_int, n: usize) -> c_int {
        c::setvbuf(real(f), b, m, n)
    }

    fn setbuf(f: usize, b: usize) {
        c::setvbuf(real(f), b, if b == 0 { 2 } else { 0 }, 1024);
    }

    fn setlinebuf(f: usize) -> c_int {
        c::setvbuf(real(f), 0, 1, 0)
    }

    fn feof(f: usize) -> c_int {
        c::feof(real(f))
    }

    fn ferror(f: usize) -> c_int {
        c::ferror(real(f))
    }

    fn clearerr(f: usize) {
        c::clearerr(real(f))
    }

    fn flockfile(f: usize) {
        c::flockfile(real(f))
    }

    fn funlockfile(f: usize) {
        c::funlockfile(real(f))
    }

    fn ftrylockfile(f: usize) -> c_int {
        c::ftrylockfile(real(f))
    }

    fn vfprintf(f: usize, t: *const u8, v: usize) -> c_int {
        printing(t, v, |t, v| c::vfprintf(real(f), t, v))
    }

    fn vfscanf(f: usize, t: *const u8, v: usize) -> c_int {
        reading(t, v, |t, v| c::vfscanf(real(f), t, v))
    }

    fn getdelim(l: *mut usize, n: *mut usize, d: c_int, f: usize) -> isize {
        let r = real(f);
        let mut k = 0;
        loop {
            let ch = c::fgetc(r);
            if ch < 0 && k == 0 {
                return -1;
            }
            if *l == 0 || k + 2 > *n {
                let m = (*n * 2).max(120);
                let p = mac::realloc(*l, m);
                if p == 0 {
                    return -1;
                }
                *l = p;
                *n = m;
            }
            if ch < 0 {
                break;
            }
            write_at(*l + k, ch as u8);
            k += 1;
            if ch == d {
                break;
            }
        }
        write_at(*l + k, 0u8);
        k as isize
    }

    fn getline(l: *mut usize, n: *mut usize, f: usize) -> isize {
        getdelim(l, n, 10, f)
    }

    fn fgetln(f: usize, n: *mut usize) -> usize {
        let r = real(f);
        let mut k = 0;
        loop {
            let ch = c::fgetc(r);
            if ch < 0 {
                break;
            }
            let (mut pointer, m): (usize, usize) = (read_at(f + 208), read_at(f + 216));
            if k == m {
                pointer = sys::realloc(pointer as *mut _, (m * 2).max(120)) as usize;
                write_at(f + 208, pointer);
                write_at(f + 216, (m * 2).max(120));
            }
            write_at(pointer + k, ch as u8);
            k += 1;
            if ch == 10 {
                break;
            }
        }
        *n = k;
        if k == 0 {
            0
        } else {
            read_at(f + 208)
        }
    }

    fn vasprintf(o: *mut usize, t: *const u8, v: usize) -> c_int {
        let mut pointer = 0;
        let n = printing(t, v, |t, v| c::vasprintf(&mut pointer, t, v));
        if n < 0 {
            *o = 0;
            return n;
        }
        *o = give(std::slice::from_raw_parts(pointer as *const u8, n as usize));
        sys::free(pointer as *mut _);
        n
    }

    fn vsscanf_l(s: *const u8, l: usize, t: *const u8, v: usize) -> c_int {
        reading(t, v, |t, v| c::vsscanf(s, t, v))
    }

    fn vsnprintf_l(b: usize, n: usize, l: usize, t: *const u8, v: usize) -> c_int {
        printing(t, v, |t, v| c::vsnprintf(b, n, t, v))
    }

    fn __vsprintf_chk(b: usize, f: c_int, n: usize, t: *const u8, v: usize) -> c_int {
        let result = vsnprintf_l(b, n, 0, t, v);
        if result >= 0 && result as usize >= n {
            too_long("sprintf")
        }
        result
    }

    fn __vsnprintf_chk(b: usize, n: usize, f: c_int, m: usize, t: *const u8, v: usize) -> c_int {
        if n > m {
            too_long("snprintf")
        }
        vsnprintf_l(b, n, 0, t, v)
    }

    fn __strcpy_chk(d: *mut u8, s: *const u8, m: usize) -> *mut u8 {
        let n = slen(s) + 1;
        if n > m {
            too_long("strcpy")
        }
        std::ptr::copy_nonoverlapping(s, d, n);
        d
    }

    fn __strcat_chk(d: *mut u8, s: *const u8, m: usize) -> *mut u8 {
        let (k, n) = (slen(d), slen(s) + 1);
        if k + n > m {
            too_long("strcat")
        }
        std::ptr::copy_nonoverlapping(s, d.add(k), n);
        d
    }

    fn __strncpy_chk(d: *mut u8, s: *const u8, n: usize, m: usize) -> *mut u8 {
        if n > m {
            too_long("strncpy")
        }
        let mut end = false;
        for i in 0..n {
            let b = if end { 0 } else { *s.add(i) };
            end |= b == 0;
            *d.add(i) = b;
        }
        d
    }

    fn __strncat_chk(d: *mut u8, s: *const u8, n: usize, m: usize) -> *mut u8 {
        let k = slen(d);
        let l = (0..n).position(|i| *s.add(i) == 0).unwrap_or(n);
        if k + l + 1 > m {
            too_long("strncat")
        }
        std::ptr::copy_nonoverlapping(s, d.add(k), l);
        *d.add(k + l) = 0;
        d
    }

    fn strlcpy(to: *mut u8, from: *const u8, room: usize) -> usize {
        let size = slen(from);
        if room > 0 {
            let count = size.min(room - 1);
            std::ptr::copy_nonoverlapping(from, to, count);
            *to.add(count) = 0;
        }
        size
    }

    fn strlcat(to: *mut u8, from: *const u8, room: usize) -> usize {
        let start = (0..room).position(|i| *to.add(i) == 0).unwrap_or(room);
        start + strlcpy(to.add(start), from, room - start)
    }

    fn __strlcpy_chk(to: *mut u8, from: *const u8, room: usize, real_room: usize) -> usize {
        if room > real_room {
            too_long("strlcpy")
        }
        strlcpy(to, from, room)
    }

    fn __strlcat_chk(to: *mut u8, from: *const u8, room: usize, real_room: usize) -> usize {
        if room > real_room {
            too_long("strlcat")
        }
        strlcat(to, from, room)
    }

    fn strnstr(s: *const u8, f: *const u8, n: usize) -> *const u8 {
        let k = slen(f);
        let l = (0..n).position(|i| *s.add(i) == 0).unwrap_or(n);
        if k == 0 {
            return s;
        }
        let (h, bytes) = (
            std::slice::from_raw_parts(s, l),
            std::slice::from_raw_parts(f, k),
        );
        h.windows(k)
            .position(|w| w == bytes)
            .map_or(std::ptr::null(), |i| s.add(i))
    }

    fn memset_s(d: *mut u8, m: usize, k: c_int, n: usize) -> c_int {
        if d.is_null() {
            return 22;
        }
        for i in 0..n.min(m) {
            d.add(i).write_volatile(k as u8);
        }
        if n > m {
            84
        } else {
            0
        }
    }

    fn strerror(e: c_int) -> usize {
        c::strerror(mac::system::to_linux(e))
    }

    fn srandomdev() {
        let mut s = 0u32;
        sys::getrandom(&mut s as *mut u32 as *mut _, 4, 0);
        c::srandom(s)
    }

    fn __assert_rtn(f: *const u8, file: *const u8, l: c_int, e: *const u8) {
        eprintln!(
            "Assertion failed: ({}), function {}, file {}, line {l}.",
            astr(e),
            astr(f),
            astr(file)
        );
        std::process::abort()
    }

    fn __maskrune(k: c_int, m: usize) -> c_int {
        (runes(k as u32) as usize & m) as c_int
    }

    fn ___runetype(k: c_int) -> usize {
        runes(k as u32) as usize
    }

    fn __toupper(k: c_int) -> c_int {
        case(k, true)
    }

    fn ___toupper(k: c_int) -> c_int {
        case(k, true)
    }

    fn __tolower(k: c_int) -> c_int {
        case(k, false)
    }

    fn ___tolower(k: c_int) -> c_int {
        case(k, false)
    }

    fn setlocale(cat: c_int, n: *const u8) -> usize {
        static NOW: Mutex<[&str; 7]> = Mutex::new(["C"; 7]);
        let mut now = NOW.lock().unwrap();
        if !(0..7).contains(&cat) {
            return 0;
        }
        if !n.is_null() {
            let text = astr(n);
            if !(matches!(
                text.as_str(),
                "" | "C" | "POSIX" | "UTF-8" | "C.UTF-8" | "C/UTF-8/C/C/C/C"
            ) || text.contains('_') && text.ends_with("UTF-8"))
            {
                return 0;
            }
            let name: &str = match text.as_str() {
                "" | "POSIX" => "C",
                s => match now.iter().find(|x| **x == s) {
                    Some(x) => x,
                    None => Box::leak(format!("{s}\0").into_boxed_str()).trim_end_matches('\0'),
                },
            };
            for index in if cat == 0 {
                0..7
            } else {
                cat as usize..cat as usize + 1
            } {
                now[index] = name;
            }
            if matches!(cat, 0 | 2) {
                let u = name.contains("UTF-8");
                UTF8.store(u, Relaxed);
                c::setlocale(0, if u { c"C.UTF-8" } else { c"C" }.as_ptr() as *const u8);
            }
        }
        let value = now[cat as usize];
        if value == "C" {
            c"C".as_ptr() as usize
        } else {
            value.as_ptr() as usize
        }
    }

    fn os_log_create(s: *const u8, k: *const u8) -> usize {
        log_object()
    }

    fn os_log_type_enabled(l: usize, t: u8) -> bool {
        log_on()
    }

    fn os_log_is_enabled(l: usize) -> bool {
        log_on()
    }

    fn os_log_is_debug_enabled(l: usize) -> bool {
        log_on()
    }

    fn os_signpost_enabled(l: usize) -> bool {
        false
    }

    fn os_signpost_id_generate(l: usize) -> u64 {
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        N.fetch_add(1, Relaxed)
    }

    fn _os_log_impl(dso: usize, l: usize, t: u8, f: *const u8, b: *const u8, n: u32) {
        if !log_on() {
            return;
        }
        let f = astr(f);
        let mut args = vec![];
        let mut p = 2usize;
        for _ in 0..if n > 1 { *b.add(1) } else { 0 } {
            let (k, s) = (*b.add(p) >> 4, *b.add(p + 1) as usize);
            let a = b.add(p + 2) as usize;
            p += 2 + s;
            args.push(match (k, s) {
                (1, _) => continue,
                (2, 8) => astr(read_at(a)),
                (4, 8) => mac::objc::text(read_at(a)),
                (_, 8) => format!("{}", read_at::<i64>(a)),
                (_, 4) => format!("{}", read_at::<i32>(a)),
                _ => "?".into(),
            });
        }
        let (mut out, mut i, mut a) = (String::new(), f.chars().peekable(), args.into_iter());
        while let Some(letter) = i.next() {
            if letter != '%' {
                out.push(letter);
                continue;
            }
            if i.peek() == Some(&'%') {
                i.next();
                out.push('%');
                continue;
            }
            if i.peek() == Some(&'{') {
                while i.next().is_some_and(|c| c != '}') {}
            }
            while let Some(c) = i.next() {
                if c.is_ascii_alphabetic() && !"hlqLztj".contains(c) || c == '@' {
                    break;
                }
            }
            out += &a.next().unwrap_or("?".into());
        }
        eprintln!("log: {out}");
    }

    fn _os_log_error_impl(dso: usize, l: usize, t: u8, f: *const u8, b: *const u8, n: u32) {
        _os_log_impl(dso, l, t, f, b, n)
    }

    fn _os_log_fault_impl(dso: usize, l: usize, t: u8, f: *const u8, b: *const u8, n: u32) {
        _os_log_impl(dso, l, t, f, b, n)
    }

    fn _os_log_debug_impl(dso: usize, l: usize, t: u8, f: *const u8, b: *const u8, n: u32) {
        _os_log_impl(dso, l, t, f, b, n)
    }

    fn vsyslog(p: c_int, t: *const u8, v: usize) {
        if log_on() {
            let mut pointer = 0;
            printing(t, v, |t, v| c::vasprintf(&mut pointer, t, v));
            eprintln!("log: {}", astr(pointer as *const u8));
            sys::free(pointer as *mut _);
        }
    }

    fn openlog(n: usize, o: c_int, f: c_int) {}

    fn closelog() {}
}

fn too_long(f: &str) -> ! {
    eprintln!("yx: {f} would write past the end of its buffer");
    std::process::abort()
}

#[repr(C)]
struct Two<T> {
    sin: T,
    cos: T,
}

extern "C" fn sincos(x: f64) -> Two<f64> {
    let (sin, cos) = x.sin_cos();
    Two { sin, cos }
}

extern "C" fn half_up(h: u16) -> f32 {
    mac::air::half(h)
}

extern "C" fn half_down(f: f32) -> u16 {
    mac::air::to_half(f as f64)
}

extern "C" fn half_from(f: f64) -> u16 {
    mac::air::to_half(f)
}

extern "C" fn sincosf(x: f32) -> Two<f32> {
    let (sin, cos) = x.sin_cos();
    Two { sin, cos }
}

pub fn more(map: &mut HashMap<&'static str, usize>) {
    let _ = fail;
    for (name, f) in [
        ("__sincos_stret", sincos as *const () as usize),
        ("__sincosf_stret", sincosf as *const () as usize),
        ("__extendhfsf2", half_up as *const () as usize),
        ("__truncsfhf2", half_down as *const () as usize),
        ("__truncdfhf2", half_from as *const () as usize),
        ("_DefaultRuneLocale", rune_table()),
        ("_CurrentRuneLocale", mac::objc::cell(rune_table())),
        ("_os_log_default", log_object()),
        ("fopen$DARWIN_EXTSN", fopen as *const () as usize),
        ("fdopen$DARWIN_EXTSN", fdopen as *const () as usize),
    ] {
        map.insert(name, f);
    }
    unsafe {
        for (i, name) in ["__stdinp", "__stdoutp", "__stderrp"]
            .into_iter()
            .enumerate()
        {
            map.insert(name, mac::objc::cell(standard(i)));
        }
    }
}

pub unsafe fn write_whole_lines() {
    c::setvbuf(real(standard(1)), 0, 1, 0);
}

pub fn register() {
    mac::objc::define::<()>("OS_os_log", "OS_object", vec![], vec![]);
}
