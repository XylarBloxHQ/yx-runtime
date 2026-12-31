use std::ffi::{c_void, CString};
use std::os::unix::ffi::OsStrExt;
use std::sync::{Mutex, OnceLock};

use super::{files, kernel};
use crate::util::*;
use crate::{apis, sys};

pub struct CFile {
    section: [u64; 5],
    fd: i32,
    out: Vec<u8>,
    inp: Vec<u8>,
    pos: usize,
    eof: bool,
    err: bool,
    tty: bool,
}

static OPEN: Mutex<Vec<usize>> = Mutex::new(Vec::new());
static ATEXIT: Mutex<Vec<usize>> = Mutex::new(Vec::new());

fn new_file(fd: i32) -> *mut CFile {
    let file = Box::into_raw(Box::new(CFile {
        section: [0; 5],
        fd,
        out: vec![],
        inp: vec![],
        pos: 0,
        eof: false,
        err: false,
        tty: fd == 2 || unsafe { sys::isatty(fd) } == 1,
    }));
    OPEN.lock().unwrap().push(file as usize);
    file
}

fn std_files() -> &'static [usize; 3] {
    static S: OnceLock<[usize; 3]> = OnceLock::new();
    S.get_or_init(|| [0, 1, 2].map(|i| new_file(i) as usize))
}

unsafe fn locked<T>(file: *mut CFile, g: impl FnOnce(&mut CFile) -> T) -> T {
    let c = file as usize + std::mem::offset_of!(CFile, section);
    kernel::lock(c);
    let r = g(&mut *file);
    kernel::unlock(c);
    r
}

impl CFile {
    unsafe fn flush(&mut self) {
        let mut d = 0;
        while d < self.out.len() {
            let result = sys::write(
                self.fd,
                self.out[d..].as_ptr() as *const c_void,
                self.out.len() - d,
            );
            if result <= 0 {
                self.err = true;
                break;
            }
            d += result as usize;
        }
        self.out.clear();
    }

    unsafe fn put(&mut self, bytes: &[u8]) {
        if self.pos < self.inp.len() {
            sys::lseek(self.fd, self.pos as i64 - self.inp.len() as i64, 1);
        }
        self.inp.clear();
        self.pos = 0;
        self.out.extend_from_slice(bytes);
        if self.tty || self.out.len() > 16384 {
            self.flush();
        }
    }

    unsafe fn getc(&mut self) -> Option<u8> {
        if self.pos == self.inp.len() {
            self.flush();
            self.inp.resize(16384, 0);
            let result = sys::read(self.fd, self.inp.as_mut_ptr() as *mut c_void, 16384);
            self.inp.truncate(result.max(0) as usize);
            self.pos = 0;
            if result <= 0 {
                self.eof |= result == 0;
                self.err |= result < 0;
                return None;
            }
        }
        self.pos += 1;
        Some(self.inp[self.pos - 1])
    }
}

pub fn flush_all() {
    if let Ok(l) = OPEN.try_lock() {
        for f in l.iter() {
            unsafe {
                let file = &mut *(*f as *mut CFile);
                if file.section[2] == 0 || file.section[2] == sys::gettid() as u64 {
                    file.flush();
                }
            }
        }
    }
}

pub fn exit_process(c: u32) -> ! {
    unsafe {
        for m in crate::windows::pe::modules() {
            crate::windows::thread::notify(m, 0);
        }
        flush_all();
        sys::_exit(c as i32)
    }
}

unsafe fn run_atexit() {
    loop {
        let f = ATEXIT.lock().unwrap().pop();
        match f {
            Some(f) => {
                std::mem::transmute::<usize, extern "win64" fn()>(f)();
            }
            None => return,
        }
    }
}

fn exp_form(x: f64, p: usize, up: bool) -> String {
    let text = format!("{x:.p$e}");
    let (message, e) = text.split_once('e').unwrap();
    let error: i32 = e.parse().unwrap();
    format!(
        "{message}{}{}{:02}",
        if up { 'E' } else { 'e' },
        if error < 0 { '-' } else { '+' },
        error.abs()
    )
}

fn float(x: f64, letter: u8, p: Option<usize>, alt: bool) -> String {
    let up = letter.is_ascii_uppercase();
    let x = x.abs();
    if !x.is_finite() {
        let s = if x.is_nan() { "nan" } else { "inf" };
        return if up { s.to_uppercase() } else { s.into() };
    }
    let p0 = p.unwrap_or(6);
    match letter | 32 {
        b'f' => format!("{x:.p0$}"),
        b'e' => exp_form(x, p0, up),
        b'a' => {
            let b = x.to_bits();
            let (e, m) = ((b >> 52) as i64 & 0x7ff, b & ((1 << 52) - 1));
            let h = format!("{m:013x}");
            let h = h.trim_end_matches('0');
            format!(
                "0x{}{}{}p{:+}",
                (e != 0) as u8,
                if h.is_empty() { "" } else { "." },
                h,
                if x == 0.0 { 0 } else { e.max(1) - 1023 }
            )
        }
        _ => {
            let p = p0.max(1);
            let error: i32 = format!("{x:.*e}", p - 1)
                .split_once('e')
                .unwrap()
                .1
                .parse()
                .unwrap();
            let text = if error < -4 || error >= p as i32 {
                exp_form(x, p - 1, up)
            } else {
                format!("{x:.*}", (p as i32 - 1 - error) as usize)
            };
            if alt || !text.contains('.') {
                return text;
            }
            let (message, t) = match text.find(['e', 'E']) {
                Some(i) => text.split_at(i),
                None => (&text[..], ""),
            };
            format!("{}{t}", message.trim_end_matches('0').trim_end_matches('.'))
        }
    }
}

unsafe fn format(f: &[u16], wide_out: bool, mut va: *const u64) -> Vec<u16> {
    let mut o: Vec<u16> = vec![];
    let mut i = 0;
    let mut arg = || {
        let v = *va;
        va = va.add(1);
        v
    };
    while i < f.len() {
        if f[i] != b'%' as u16 {
            o.push(f[i]);
            i += 1;
            continue;
        }
        i += 1;
        let (mut left, mut plus, mut space, mut alt, mut zero) =
            (false, false, false, false, false);
        let at = |i: usize| f.get(i).map_or(0, |c| *c as u8);
        loop {
            match at(i) {
                b'-' => left = true,
                b'+' => plus = true,
                b' ' => space = true,
                b'#' => alt = true,
                b'0' => zero = true,
                _ => break,
            }
            i += 1;
        }
        let mut width = 0usize;
        if at(i) == b'*' {
            let w = arg() as i32;
            left |= w < 0;
            width = w.unsigned_abs() as usize;
            i += 1;
        } else {
            while at(i).is_ascii_digit() {
                width = width * 10 + (at(i) - 48) as usize;
                i += 1;
            }
        }
        let mut prec = None;
        if at(i) == b'.' {
            i += 1;
            if at(i) == b'*' {
                let p = arg() as i32;
                prec = (p >= 0).then_some(p as usize);
                i += 1;
            } else {
                let mut p = 0;
                while at(i).is_ascii_digit() {
                    p = p * 10 + (at(i) - 48) as usize;
                    i += 1;
                }
                prec = Some(p);
            }
        }
        let mut size = 4;
        let mut l = 0;
        loop {
            match at(i) {
                b'h' => {
                    size = if size == 2 { 1 } else { 2 };
                    l = -1;
                }
                b'l' => {
                    l += 1;
                    if l > 1 {
                        size = 8;
                    }
                }
                b'j' | b'z' | b't' | b'L' => size = 8,
                b'w' => l = 1,
                b'I' => {
                    if at(i + 1) == b'6' {
                        size = 8;
                        i += 2;
                    } else if at(i + 1) == b'3' {
                        i += 2;
                    } else {
                        size = 8;
                    }
                }
                _ => break,
            }
            i += 1;
        }
        let letter = at(i);
        i += 1;
        let (mut pre, mut body): (String, Vec<u16>) = (String::new(), vec![]);
        let mut num = true;
        match letter {
            b'%' => {
                o.push(b'%' as u16);
                continue;
            }
            0 => break,
            b'd' | b'i' => {
                let value = arg();
                let v = match size {
                    1 => value as i8 as i64,
                    2 => value as i16 as i64,
                    4 => value as i32 as i64,
                    _ => value as i64,
                };
                pre = if v < 0 {
                    "-"
                } else if plus {
                    "+"
                } else if space {
                    " "
                } else {
                    ""
                }
                .into();
                let text = v.unsigned_abs().to_string();
                let s = if prec == Some(0) && v == 0 {
                    String::new()
                } else {
                    format!("{text:0>0$}", prec.unwrap_or(1))
                };
                if prec.is_some() {
                    zero = false;
                }
                body = wide(&s);
            }
            b'u' | b'x' | b'X' | b'o' | b'p' => {
                let value = arg();
                let v = if letter == b'p' {
                    value
                } else {
                    match size {
                        1 => value as u8 as u64,
                        2 => value as u16 as u64,
                        4 => value as u32 as u64,
                        _ => value,
                    }
                };
                let text = match letter {
                    b'u' => v.to_string(),
                    b'x' => format!("{v:x}"),
                    b'X' => format!("{v:X}"),
                    b'o' => format!("{v:o}"),
                    _ => format!("{v:016X}"),
                };
                let s = if prec == Some(0) && v == 0 {
                    String::new()
                } else {
                    format!("{text:0>0$}", prec.unwrap_or(1))
                };
                if prec.is_some() {
                    zero = false;
                }
                if alt && v != 0 {
                    pre = match letter {
                        b'x' => "0x",
                        b'X' => "0X",
                        b'o' => "0",
                        _ => "",
                    }
                    .into();
                }
                body = wide(&s);
            }
            b'e' | b'E' | b'f' | b'F' | b'g' | b'G' | b'a' | b'A' => {
                let x = f64::from_bits(arg());
                pre = if x.is_sign_negative() {
                    "-"
                } else if plus {
                    "+"
                } else if space {
                    " "
                } else {
                    ""
                }
                .into();
                if !x.is_finite() {
                    zero = false;
                }
                body = wide(&float(x, letter, prec, alt));
            }
            b'c' | b'C' => {
                num = false;
                let value = arg();
                let w = l > 0 || (letter == b'C') != wide_out && l == 0;
                if w && !wide_out {
                    body = String::from_utf16_lossy(&[value as u16])
                        .bytes()
                        .map(|b| b as u16)
                        .collect();
                } else {
                    body.push(if w { value as u16 } else { value as u8 as u16 });
                }
            }
            b's' | b'S' => {
                num = false;
                let pointer = arg() as usize;
                let w = l > 0 || (letter == b'S') != wide_out && l == 0;
                let max = prec.unwrap_or(usize::MAX);
                if pointer == 0 {
                    body = wide("(null)");
                    body.truncate(max);
                } else if w {
                    let mut count = 0;
                    while count < max && read_at::<u16>(pointer + count * 2) != 0 {
                        count += 1;
                    }
                    if wide_out {
                        body = (0..count).map(|k| read_at(pointer + k * 2)).collect();
                    } else {
                        body = wstrn(pointer as *const u16, count)
                            .bytes()
                            .take(max)
                            .map(|b| b as u16)
                            .collect();
                    }
                } else {
                    let mut n = 0;
                    while n < max && read_at::<u8>(pointer + n) != 0 {
                        n += 1;
                    }
                    let bytes = std::slice::from_raw_parts(pointer as *const u8, n);
                    body = if wide_out {
                        wide(&String::from_utf8_lossy(bytes))
                    } else {
                        bytes.iter().map(|b| *b as u16).collect()
                    };
                }
            }
            b'n' => {
                let p = arg() as *mut i32;
                *p = o.len() as i32;
                continue;
            }
            _ => {
                num = false;
                body.push(letter as u16);
            }
        }
        let pad = width.saturating_sub(pre.len() + body.len());
        if !left && !(zero && num) {
            o.extend(std::iter::repeat_n(b' ' as u16, pad));
        }
        o.extend(pre.bytes().map(|b| b as u16));
        if !left && zero && num {
            o.extend(std::iter::repeat_n(b'0' as u16, pad));
        }
        o.extend(body);
        if left {
            o.extend(std::iter::repeat_n(b' ' as u16, pad));
        }
    }
    o
}

unsafe fn narrow_fmt(f: *const u8, va: *const u64) -> Vec<u8> {
    let bytes: Vec<u16> = std::slice::from_raw_parts(f, slen(f))
        .iter()
        .map(|b| *b as u16)
        .collect();
    format(&bytes, false, va).iter().map(|c| *c as u8).collect()
}

unsafe fn wide_fmt(f: *const u16, va: *const u64) -> Vec<u16> {
    format(std::slice::from_raw_parts(f, wlen(f)), true, va)
}

unsafe fn into_buf<T: Copy + Default>(s: &[T], b: *mut T, count: usize, opt: u64) -> i32 {
    if b.is_null() || count == 0 {
        return s.len() as i32;
    }
    let k = s.len().min(count);
    std::ptr::copy_nonoverlapping(s.as_ptr(), b, k);
    if k < count {
        *b.add(k) = T::default();
        return k as i32;
    }
    if opt & 1 == 0 || opt & 2 != 0 {
        *b.add(count - 1) = T::default();
    }
    if opt & 2 != 0 {
        s.len() as i32
    } else if opt & 1 != 0 && s.len() == count {
        count as i32
    } else {
        -1
    }
}

fn parse_int(bytes: &[u8], mut base: u32) -> (i128, usize) {
    let mut i = bytes.iter().take_while(|c| c.is_ascii_whitespace()).count();
    let neg = bytes.get(i) == Some(&b'-');
    if matches!(bytes.get(i), Some(b'-' | b'+')) {
        i += 1;
    }
    if (base == 0 || base == 16)
        && bytes.get(i) == Some(&b'0')
        && bytes.get(i + 1).is_some_and(|c| c | 32 == b'x')
        && bytes.get(i + 2).is_some_and(|c| c.is_ascii_hexdigit())
    {
        i += 2;
        base = 16;
    } else if base == 0 {
        base = if bytes.get(i) == Some(&b'0') { 8 } else { 10 };
    }
    let (st, mut v) = (i, 0i128);
    while let Some(d) = bytes.get(i).and_then(|c| (*c as char).to_digit(base)) {
        v = (v * base as i128 + d as i128).min(1 << 100);
        i += 1;
    }
    if i == st {
        return (0, 0);
    }
    (if neg { -v } else { v }, i)
}

fn parse_float(bytes: &[u8]) -> (f64, usize) {
    let ws = bytes.iter().take_while(|c| c.is_ascii_whitespace()).count();
    let data = &bytes[ws..];
    let mut i = matches!(data.first(), Some(b'-' | b'+')) as usize;
    for w in ["infinity", "inf", "nan"] {
        if data.len() >= i + w.len() && data[i..i + w.len()].eq_ignore_ascii_case(w.as_bytes()) {
            let end = i + w.len();
            return (
                std::str::from_utf8(&data[..end]).unwrap().parse().unwrap(),
                ws + end,
            );
        }
    }
    let dig = |mut i: usize| {
        let s = i;
        while data.get(i).is_some_and(|c| c.is_ascii_digit()) {
            i += 1;
        }
        (i, i - s)
    };
    let (a, n) = dig(i);
    i = a;
    let mut d = n;
    if data.get(i) == Some(&b'.') {
        let (a, n) = dig(i + 1);
        if n + d > 0 {
            i = a;
            d += n;
        }
    }
    if d == 0 {
        return (0.0, 0);
    }
    if data.get(i).is_some_and(|c| c | 32 == b'e') {
        let j = i + 1 + matches!(data.get(i + 1), Some(b'-' | b'+')) as usize;
        let (a, n) = dig(j);
        if n > 0 {
            i = a;
        }
    }
    (
        std::str::from_utf8(&data[..i])
            .unwrap()
            .parse()
            .unwrap_or(0.0),
        ws + i,
    )
}

unsafe fn scan(bytes: &[u8], data: &[u8], mut va: *const usize) -> i32 {
    let (mut place, mut i, mut got) = (0, 0, 0);
    let mut arg = || {
        let v = *va;
        va = va.add(1);
        v
    };
    while i < data.len() {
        if data[i].is_ascii_whitespace() {
            while bytes.get(place).is_some_and(|c| c.is_ascii_whitespace()) {
                place += 1;
            }
            i += 1;
            continue;
        }
        if data[i] != b'%' || data.get(i + 1) == Some(&b'%') {
            if data[i] == b'%' {
                i += 1;
            }
            if bytes.get(place) != Some(&data[i]) {
                return if place >= bytes.len() && got == 0 {
                    -1
                } else {
                    got
                };
            }
            place += 1;
            i += 1;
            continue;
        }
        i += 1;
        let skip = data.get(i) == Some(&b'*');
        i += skip as usize;
        let mut w = 0;
        while data.get(i).is_some_and(|c| c.is_ascii_digit()) {
            w = w * 10 + (data[i] - 48) as usize;
            i += 1;
        }
        let mut size = 4;
        let mut l = 0;
        while let Some(letter) = data.get(i) {
            match letter {
                b'h' => size /= 2,
                b'l' => {
                    l += 1;
                    if l == 2 {
                        size = 8;
                    }
                }
                b'j' | b'z' | b't' | b'L' => size = 8,
                _ => break,
            }
            i += 1;
        }
        let letter = data.get(i).copied().unwrap_or(0);
        i += 1;
        if letter == b'n' {
            write_at(arg(), place as i32);
            continue;
        }
        if !matches!(letter, b'c' | b'[') {
            while bytes.get(place).is_some_and(|c| c.is_ascii_whitespace()) {
                place += 1;
            }
        }
        if place >= bytes.len() {
            return if got == 0 { -1 } else { got };
        }
        let t = &bytes[place..if w > 0 {
            (place + w).min(bytes.len())
        } else {
            bytes.len()
        }];
        let n = match letter {
            b'd' | b'i' | b'u' | b'x' | b'X' | b'o' | b'p' => {
                let (v, n) = parse_int(
                    t,
                    match letter {
                        b'i' => 0,
                        b'x' | b'X' | b'p' => 16,
                        b'o' => 8,
                        _ => 10,
                    },
                );
                if n > 0 && !skip {
                    let a = arg();
                    match if letter == b'p' { 8 } else { size } {
                        1 => write_at(a, v as u8),
                        2 => write_at(a, v as u16),
                        4 => write_at(a, v as u32),
                        _ => write_at(a, v as u64),
                    }
                }
                n
            }
            b'e' | b'f' | b'g' | b'a' | b'E' | b'G' => {
                let (value, n) = parse_float(t);
                if n > 0 && !skip {
                    let a = arg();
                    if l > 0 || size == 8 {
                        write_at(a, value)
                    } else {
                        write_at(a, value as f32)
                    }
                }
                n
            }
            b'c' => {
                let n = w.max(1);
                if t.len() < n {
                    0
                } else {
                    if !skip {
                        std::ptr::copy_nonoverlapping(t.as_ptr(), arg() as *mut u8, n);
                    }
                    n
                }
            }
            _ => {
                let mut set = [letter == b's'; 256];
                if letter == b's' {
                    for b in b" \t\n\r\x0b\x0c" {
                        set[*b as usize] = false;
                    }
                } else {
                    let not = data.get(i) == Some(&b'^');
                    i += not as usize;
                    let st = i;
                    while i < data.len() && (data[i] != b']' || i == st) {
                        if i + 2 < data.len() && data[i + 1] == b'-' && data[i + 2] != b']' {
                            for b in data[i]..=data[i + 2] {
                                set[b as usize] = true;
                            }
                            i += 3;
                        } else {
                            set[data[i] as usize] = true;
                            i += 1;
                        }
                    }
                    i += 1;
                    if not {
                        set.iter_mut().for_each(|b| *b = !*b);
                    }
                }
                let n = t.iter().take_while(|b| set[**b as usize]).count();
                if n > 0 && !skip {
                    let a = arg();
                    std::ptr::copy_nonoverlapping(t.as_ptr(), a as *mut u8, n);
                    write_at(a + n, 0u8);
                }
                n
            }
        };
        if n == 0 {
            return got;
        }
        place += n;
        got += !skip as i32;
    }
    got
}

unsafe fn cmp(a: *const u8, byte: *const u8, count: usize, fold: bool) -> i32 {
    for i in 0..count {
        let (mut x, mut y) = (*a.add(i), *byte.add(i));
        if fold {
            x = x.to_ascii_lowercase();
            y = y.to_ascii_lowercase();
        }
        if x != y {
            return x as i32 - y as i32;
        }
        if x == 0 {
            break;
        }
    }
    0
}

unsafe fn wcmp(a: *const u16, b: *const u16, count: usize) -> i32 {
    for i in 0..count {
        let (x, y) = (*a.add(i), *b.add(i));
        if x != y {
            return if x < y { -1 } else { 1 };
        }
        if x == 0 {
            break;
        }
    }
    0
}

unsafe fn open_c(name: &str, message: &str) -> *mut CFile {
    let plus = message.contains('+');
    let fl = match message.as_bytes().first() {
        Some(b'r') => {
            if plus {
                2
            } else {
                0
            }
        }
        Some(b'w') => 0x240 | if plus { 2 } else { 1 },
        Some(b'a') => 0x440 | if plus { 2 } else { 1 },
        _ => {
            *_errno() = 22;
            return std::ptr::null_mut();
        }
    };
    let c = CString::new(files::host(name).as_os_str().as_bytes()).unwrap();
    let fd = sys::open(c.as_ptr(), fl | 0x80000, 0o644);
    if fd < 0 {
        *_errno() = sys::errno();
        return std::ptr::null_mut();
    }
    new_file(fd)
}

struct Start {
    argv: Vec<usize>,
    wargv: Vec<usize>,
    env: Vec<usize>,
    wenv: Vec<usize>,
}

fn start() -> &'static (Start, [usize; 6]) {
    static S: OnceLock<(Start, [usize; 6])> = OnceLock::new();
    S.get_or_init(|| {
        let a = |s: &str| {
            Box::leak(s.bytes().chain([0]).collect::<Vec<u8>>().into_boxed_slice()).as_ptr()
                as usize
        };
        let w = |text: &str| {
            Box::leak(
                wide(text)
                    .into_iter()
                    .chain([0])
                    .collect::<Vec<u16>>()
                    .into_boxed_slice(),
            )
            .as_ptr() as usize
        };
        let args = kernel::ARGS.get().unwrap();
        let env: Vec<String> = kernel::ENV
            .lock()
            .unwrap()
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect();
        let z = |v: Vec<usize>| v.into_iter().chain([0]).collect::<Vec<_>>();
        let start = Start {
            argv: z(args.iter().map(|x| a(x)).collect()),
            wargv: z(args.iter().map(|x| w(x)).collect()),
            env: z(env.iter().map(|x| a(x)).collect()),
            wenv: z(env.iter().map(|x| w(x)).collect()),
        };
        let cmdline = kernel::cmdline();
        let p = [
            args.len(),
            start.argv.as_ptr() as usize,
            start.wargv.as_ptr() as usize,
            start.env.as_ptr() as usize,
            start.wenv.as_ptr() as usize,
            cmdline.1 as usize,
        ];
        (start, p)
    })
}

fn start_ptr(i: usize) -> usize {
    let s = start();
    let _ = (&s.0.argv, &s.0.wargv, &s.0.env, &s.0.wenv);
    &s.1[i] as *const usize as usize
}

unsafe fn after_name(c: usize, at: impl Fn(usize) -> u16) -> usize {
    let mut i = c;
    let mut q = false;
    while at(i) != 0 && (q || at(i) > 32) {
        if at(i) == 34 {
            q = !q;
        }
        i += 1;
    }
    while at(i) != 0 && at(i) <= 32 {
        i += 1;
    }
    i
}

macro_rules! maths {
    ($($n:ident $f:ident $m:ident($($a:ident),*);)*) => {
        mod maths {
            $(
                pub unsafe extern "win64" fn $n(x: f64 $(, $a: f64)*) -> f64 { x.$m($($a),*) }

                pub unsafe extern "win64" fn $f(x: f32 $(, $a: f32)*) -> f32 { x.$m($($a),*) }
            )*

            pub fn table(v: &mut std::collections::HashMap<&'static str, usize>) {
                $(
                    v.insert(stringify!($n), $n as *const () as usize);
                    v.insert(stringify!($f), $f as *const () as usize);
                )*
            }
        }
    };
}
maths! {
    sin sinf sin();
    cos cosf cos();
    tan tanf tan();
    asin asinf asin();
    acos acosf acos();
    atan atanf atan();
    atan2 atan2f atan2(y);
    sinh sinhf sinh();
    cosh coshf cosh();
    tanh tanhf tanh();
    exp expf exp();
    exp2 exp2f exp2();
    expm1 expm1f exp_m1();
    log logf ln();
    log2 log2f log2();
    log10 log10f log10();
    log1p log1pf ln_1p();
    pow powf powf(y);
    sqrt sqrtf sqrt();
    cbrt cbrtf cbrt();
    hypot hypotf hypot(y);
    floor floorf floor();
    ceil ceilf ceil();
    round roundf round();
    trunc truncf trunc();
    rint rintf round_ties_even();
    nearbyint nearbyintf round_ties_even();
    fabs fabsf abs();
    fmin fminf min(y);
    fmax fmaxf max(y);
    copysign copysignf copysign(y);
    fma fmaf mul_add(y, z);
}

unsafe fn found(d: usize, o: usize) {
    let t = |i: usize| read_at::<i64>(d + i) / 10_000_000 - 11_644_473_600;
    write_at(o, read_at::<u32>(d));
    write_at(o + 8, t(4));
    write_at(o + 16, t(12));
    write_at(o + 24, t(20));
    write_at(
        o + 32,
        (read_at::<u32>(d + 28) as i64) << 32 | read_at::<u32>(d + 32) as i64,
    );
    put_ansi(&wstr((d + 44) as *const u16), (o + 40) as *mut u8, 260);
}

mod plain {
    use super::*;

    apis! {

        fn _set_app_type(t: i32) {}

        fn _set_new_mode(m: i32) -> i32 {
            0
        }

        fn _configthreadlocale(m: i32) -> i32 {
            1
        }

        fn _configure_narrow_argv(m: i32) -> i32 {
            0
        }

        fn _configure_wide_argv(m: i32) -> i32 {
            0
        }

        fn _initialize_narrow_environment() -> i32 {
            0
        }

        fn _initialize_wide_environment() -> i32 {
            0
        }

        fn _get_initial_narrow_environment() -> usize {
            read_at(start_ptr(3))
        }

        fn _get_initial_wide_environment() -> usize {
            read_at(start_ptr(4))
        }

        fn _get_narrow_winmain_command_line() -> usize {
            after_name(kernel::cmdline().1 as usize, |p| read_at::<u8>(p) as u16)
        }

        fn _get_wide_winmain_command_line() -> usize {
            let b = kernel::cmdline().0 as usize;
            b + after_name(0, |i| read_at::<u16>(b + i * 2)) * 2
        }

        fn __p___argc() -> usize {
            start_ptr(0)
        }

        fn __p___argv() -> usize {
            start_ptr(1)
        }

        fn __p___wargv() -> usize {
            start_ptr(2)
        }

        fn __p__environ() -> usize {
            start_ptr(3)
        }

        fn __p__wenviron() -> usize {
            start_ptr(4)
        }

        fn __p__acmdln() -> usize {
            start_ptr(5)
        }

        fn __p__commode() -> *mut i32 {
            static mut V: i32 = 0;
            &raw mut V
        }

        fn __p__fmode() -> *mut i32 {
            static mut V: i32 = 0x8000;
            &raw mut V
        }

        fn _set_fmode(m: i32) -> i32 {
            0
        }

        fn _set_invalid_parameter_handler(f: usize) -> usize {
            0
        }

        fn _set_thread_local_invalid_parameter_handler(f: usize) -> usize {
            0
        }

        fn _invalid_parameter_noinfo() {}

        fn _seh_filter_exe(c: u32, p: usize) -> i32 {
            0
        }

        fn _seh_filter_dll(c: u32, p: usize) -> i32 {
            0
        }

        fn __setusermatherr(f: usize) {}

        fn _fpreset() {}

        fn _controlfp_s(o: *mut u32, a: u32, m: u32) -> i32 {
            if !o.is_null() {
                *o = 0x9001f;
            }
            0
        }

        fn _initterm(a: *const usize, b: *const usize) {
            let mut p = a;
            while p < b {
                if *p != 0 {
                    std::mem::transmute::<usize, extern "win64" fn()>(*p)();
                }
                p = p.add(1);
            }
        }

        fn _initterm_e(a: *const usize, b: *const usize) -> i32 {
            let mut p = a;
            while p < b {
                if *p != 0 {
                    let result = std::mem::transmute::<usize, extern "win64" fn() -> i32>(*p)();
                    if result != 0 {
                        return result;
                    }
                }
                p = p.add(1);
            }
            0
        }

        fn _crt_atexit(f: usize) -> i32 {
            ATEXIT.lock().unwrap().push(f);
            0
        }

        fn _register_thread_local_exe_atexit_callback(f: usize) {}

        fn _initialize_onexit_table(t: usize) -> i32 {
            write_at(t, [0usize; 3]);
            0
        }

        fn _register_onexit_function(t: usize, f: usize) -> i32 {
            ATEXIT.lock().unwrap().push(f);
            0
        }

        fn _execute_onexit_table(t: usize) -> i32 {
            0
        }

        fn _cexit() {
            run_atexit();
            flush_all();
        }

        fn _c_exit() {}

        fn exit(c: i32) {
            run_atexit();
            exit_process(c as u32)
        }

        fn _exit(c: i32) {
            flush_all();
            sys::_exit(c)
        }

        fn quick_exit(c: i32) {
            flush_all();
            sys::_exit(c)
        }

        fn abort() {
            flush_all();
            eprintln!("yx: the program called abort()");
            sys::_exit(3)
        }

        fn terminate() {
            abort()
        }

        fn _beginthreadex(
            sa: usize,
            stack: u32,
            f: usize,
            arg: usize,
            flags: u32,
            id: *mut u32,
        ) -> usize {
            kernel::CreateThread(sa, stack as usize, f, arg, flags, id)
        }

        fn _endthreadex(c: u32) {
            crate::windows::thread::end(c)
        }

        fn _errno() -> *mut i32 {
            thread_local! {
                static E: std::cell::Cell<i32> = const { std::cell::Cell::new(0) };
            }
            E.with(|e| e.as_ptr())
        }

        fn getenv(n: *const u8) -> usize {
            let key = astr(n);
            let e = read_at::<usize>(start_ptr(3));
            let mut i = 0;
            loop {
                let pointer: usize = read_at(e + i * 8);
                if pointer == 0 {
                    return 0;
                }
                if cmp(pointer as *const u8, n, key.len(), true) == 0 && read_at::<u8>(pointer + key.len()) == b'=' {
                    return pointer + key.len() + 1;
                }
                i += 1;
            }
        }

        fn strerror(e: i32) -> *const u8 {
            match e {
                0 => c"No error",
                2 => c"No such file or directory",
                12 => c"Not enough space",
                13 => c"Permission denied",
                17 => c"File exists",
                22 => c"Invalid argument",
                _ => c"Unknown error",
            }
            .as_ptr() as *const u8
        }

        fn setlocale(c: i32, n: *const u8) -> *const u8 {
            c"C".as_ptr() as *const u8
        }

        fn localeconv() -> usize {
            static L: OnceLock<[usize; 19]> = OnceLock::new();
            L.get_or_init(|| {
                let e = c"".as_ptr() as usize;
                let mut list = [e; 19];
                list[0] = c".".as_ptr() as usize;
                list[10] = !0;
                list
            })
            .as_ptr() as usize
        }

        fn _time64(o: *mut i64) -> i64 {
            let seconds = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_secs() as i64;
            if !o.is_null() {
                *o = seconds;
            }
            seconds
        }

        fn clock() -> i32 {
            kernel::GetTickCount() as i32 - 1000
        }

        fn rand() -> i32 {
            let seed = SEED.with(|s| {
                let v = s.get().wrapping_mul(214013).wrapping_add(2531011);
                s.set(v);
                v
            });
            (seed >> 16 & 0x7fff) as i32
        }

        fn srand(n: u32) {
            SEED.with(|s| s.set(n))
        }

        fn malloc(n: usize) -> *mut c_void {
            sys::malloc(n.max(1))
        }

        fn calloc(n: usize, m: usize) -> *mut c_void {
            sys::calloc(n.max(1), m.max(1))
        }

        fn realloc(p: *mut c_void, n: usize) -> *mut c_void {
            if n == 0 {
                sys::free(p);
                return std::ptr::null_mut();
            }
            sys::realloc(p, n)
        }

        fn free(p: *mut c_void) {
            sys::free(p)
        }

        fn _msize(p: *mut c_void) -> usize {
            sys::malloc_usable_size(p)
        }

        fn _aligned_malloc(n: usize, a: usize) -> *mut c_void {
            let a = a.max(16);
            sys::aligned_alloc(a, (n.max(1) + a - 1) & !(a - 1))
        }

        fn _aligned_free(p: *mut c_void) {
            sys::free(p)
        }

        fn _callnewh(n: usize) -> i32 {
            0
        }

        fn memcpy(d: *mut u8, s: *const u8, n: usize) -> *mut u8 {
            std::ptr::copy(s, d, n);
            d
        }

        fn memmove(d: *mut u8, s: *const u8, n: usize) -> *mut u8 {
            std::ptr::copy(s, d, n);
            d
        }

        fn memset(d: *mut u8, c: i32, n: usize) -> *mut u8 {
            std::ptr::write_bytes(d, c as u8, n);
            d
        }

        fn memcmp(a: *const u8, b: *const u8, n: usize) -> i32 {
            std::slice::from_raw_parts(a, n).cmp(std::slice::from_raw_parts(b, n)) as i32
        }

        fn memchr(s: *const u8, c: i32, n: usize) -> usize {
            std::slice::from_raw_parts(s, n)
                .iter()
                .position(|b| *b == c as u8)
                .map_or(0, |i| s as usize + i)
        }

        fn strlen(s: *const u8) -> usize {
            slen(s)
        }

        fn strnlen(s: *const u8, n: usize) -> usize {
            let mut i = 0;
            while i < n && *s.add(i) != 0 {
                i += 1;
            }
            i
        }

        fn wcslen(s: *const u16) -> usize {
            wlen(s)
        }

        fn wcsnlen(s: *const u16, n: usize) -> usize {
            let mut i = 0;
            while i < n && *s.add(i) != 0 {
                i += 1;
            }
            i
        }

        fn strcmp(a: *const u8, b: *const u8) -> i32 {
            cmp(a, b, usize::MAX, false)
        }

        fn strncmp(a: *const u8, b: *const u8, n: usize) -> i32 {
            cmp(a, b, n, false)
        }

        fn _stricmp(a: *const u8, b: *const u8) -> i32 {
            cmp(a, b, usize::MAX, true)
        }

        fn _strnicmp(a: *const u8, b: *const u8, n: usize) -> i32 {
            cmp(a, b, n, true)
        }

        fn wcscmp(a: *const u16, b: *const u16) -> i32 {
            wcmp(a, b, usize::MAX)
        }

        fn wcsncmp(a: *const u16, b: *const u16, n: usize) -> i32 {
            wcmp(a, b, n)
        }

        fn strcpy(d: *mut u8, s: *const u8) -> *mut u8 {
            std::ptr::copy(s, d, slen(s) + 1);
            d
        }

        fn strcat(d: *mut u8, s: *const u8) -> *mut u8 {
            strcpy(d.add(slen(d)), s);
            d
        }

        fn strncpy(d: *mut u8, s: *const u8, n: usize) -> *mut u8 {
            let k = strnlen(s, n);
            std::ptr::copy(s, d, k);
            std::ptr::write_bytes(d.add(k), 0, n - k);
            d
        }

        fn wcscpy(d: *mut u16, s: *const u16) -> *mut u16 {
            std::ptr::copy(s, d, wlen(s) + 1);
            d
        }

        fn strchr(s: *const u8, c: i32) -> usize {
            let mut p = s;
            loop {
                if *p == c as u8 {
                    return p as usize;
                }
                if *p == 0 {
                    return 0;
                }
                p = p.add(1);
            }
        }

        fn strrchr(s: *const u8, c: i32) -> usize {
            let mut i = slen(s) + 1;
            while i > 0 {
                i -= 1;
                if *s.add(i) == c as u8 {
                    return s as usize + i;
                }
            }
            0
        }

        fn wcschr(s: *const u16, c: u16) -> usize {
            let mut p = s;
            loop {
                if *p == c {
                    return p as usize;
                }
                if *p == 0 {
                    return 0;
                }
                p = p.add(1);
            }
        }

        fn wcsrchr(s: *const u16, c: u16) -> usize {
            let mut i = wlen(s) + 1;
            while i > 0 {
                i -= 1;
                if *s.add(i) == c {
                    return s as usize + i * 2;
                }
            }
            0
        }

        fn strstr(s: *const u8, n: *const u8) -> usize {
            let (bytes, data) = (
                std::slice::from_raw_parts(s, slen(s)),
                std::slice::from_raw_parts(n, slen(n)),
            );
            if data.is_empty() {
                return s as usize;
            }
            bytes.windows(data.len())
                .position(|w| w == data)
                .map_or(0, |i| s as usize + i)
        }

        fn _strdup(s: *const u8) -> *mut u8 {
            let d = sys::malloc(slen(s) + 1) as *mut u8;
            strcpy(d, s)
        }

        fn tolower(c: i32) -> i32 {
            if (65..91).contains(&c) {
                c + 32
            } else {
                c
            }
        }

        fn toupper(c: i32) -> i32 {
            if (97..123).contains(&c) {
                c - 32
            } else {
                c
            }
        }

        fn isdigit(c: i32) -> i32 {
            (48..58).contains(&c) as i32
        }

        fn isspace(c: i32) -> i32 {
            (c == 32 || (9..14).contains(&c)) as i32
        }

        fn isalpha(c: i32) -> i32 {
            (c as u32 | 32).checked_sub(97).is_some_and(|x| x < 26) as i32
        }

        fn isalnum(c: i32) -> i32 {
            isalpha(c) | isdigit(c)
        }

        fn isprint(c: i32) -> i32 {
            (32..127).contains(&c) as i32
        }

        fn mbrtowc(o: *mut u16, s: *const u8, n: usize, st: usize) -> isize {
            if s.is_null() {
                return 0;
            }
            if n == 0 {
                return -2;
            }
            let l = match *s {
                0 => {
                    if !o.is_null() {
                        *o = 0;
                    }
                    return 0;
                }
                1..=0x7f => 1,
                0xc2..=0xdf => 2,
                0xe0..=0xef => 3,
                _ => {
                    *_errno() = 42;
                    return -1;
                }
            };
            if n < l {
                return -2;
            }
            match std::str::from_utf8(std::slice::from_raw_parts(s, l)) {
                Ok(text) => {
                    if !o.is_null() {
                        *o = text.chars().next().unwrap() as u16;
                    }
                    l as isize
                }
                Err(_) => {
                    *_errno() = 42;
                    -1
                }
            }
        }

        fn wcrtomb(o: *mut u8, c: u16, st: usize) -> isize {
            if o.is_null() {
                return 1;
            }
            match char::from_u32(c as u32) {
                Some(letter) => {
                    let mut b = [0; 4];
                    let s = letter.encode_utf8(&mut b);
                    std::ptr::copy(s.as_ptr(), o, s.len());
                    s.len() as isize
                }
                None => {
                    *_errno() = 42;
                    -1
                }
            }
        }

        fn qsort(
            b: *mut u8,
            n: usize,
            sz: usize,
            f: extern "win64" fn(*const u8, *const u8) -> i32,
        ) {
            if n < 2 || sz == 0 {
                return;
            }
            let old = std::slice::from_raw_parts(b, n * sz).to_vec();
            let mut ix: Vec<usize> = (0..n).collect();
            let p = old.as_ptr();

            let mut tmp = ix.clone();
            let mut w = 1;
            while w < n {
                let mut start = 0;
                while start < n {
                    let (m, end) = ((start + w).min(n), (start + 2 * w).min(n));
                    let (mut i, mut j) = (start, m);
                    for index in start..end {
                        if i < m && (j >= end || f(p.add(ix[i] * sz), p.add(ix[j] * sz)) <= 0) {
                            tmp[index] = ix[i];
                            i += 1;
                        } else {
                            tmp[index] = ix[j];
                            j += 1;
                        }
                    }
                    start = end;
                }
                std::mem::swap(&mut ix, &mut tmp);
                w *= 2;
            }
            for (k, i) in ix.iter().enumerate() {
                std::ptr::copy_nonoverlapping(p.add(i * sz), b.add(k * sz), sz);
            }
        }

        fn atoi(s: *const u8) -> i32 {
            parse_int(std::slice::from_raw_parts(s, slen(s)), 10).0 as i32
        }

        fn atof(s: *const u8) -> f64 {
            parse_float(std::slice::from_raw_parts(s, slen(s))).0
        }

        fn strtod(s: *const u8, e: *mut *const u8) -> f64 {
            let (value, n) = parse_float(std::slice::from_raw_parts(s, slen(s)));
            if !e.is_null() {
                *e = s.add(n);
            }
            value
        }

        fn strtol(s: *const u8, e: *mut *const u8, b: u32) -> i32 {
            let (v, n) = parse_int(std::slice::from_raw_parts(s, slen(s)), b);
            if !e.is_null() {
                *e = s.add(n);
            }
            let c = v.clamp(i32::MIN as i128, i32::MAX as i128);
            if c != v {
                *_errno() = 34;
            }
            c as i32
        }

        fn strtoul(s: *const u8, e: *mut *const u8, b: u32) -> u32 {
            let (v, n) = parse_int(std::slice::from_raw_parts(s, slen(s)), b);
            if !e.is_null() {
                *e = s.add(n);
            }
            if v.abs() > u32::MAX as i128 {
                *_errno() = 34;
                return !0;
            }
            v as u32
        }

        fn strtoll(s: *const u8, e: *mut *const u8, b: u32) -> i64 {
            let (v, n) = parse_int(std::slice::from_raw_parts(s, slen(s)), b);
            if !e.is_null() {
                *e = s.add(n);
            }
            let c = v.clamp(i64::MIN as i128, i64::MAX as i128);
            if c != v {
                *_errno() = 34;
            }
            c as i64
        }

        fn strtoull(s: *const u8, e: *mut *const u8, b: u32) -> u64 {
            let (v, n) = parse_int(std::slice::from_raw_parts(s, slen(s)), b);
            if !e.is_null() {
                *e = s.add(n);
            }
            if v.abs() > u64::MAX as i128 {
                *_errno() = 34;
                return !0;
            }
            v as u64
        }

        fn atoll(s: *const u8) -> i64 {
            parse_int(std::slice::from_raw_parts(s, slen(s)), 10).0 as i64
        }

        fn div(a: i32, b: i32) -> u64 {
            a.wrapping_div(b) as u32 as u64 | (a.wrapping_rem(b) as u32 as u64) << 32
        }

        fn _hypot(x: f64, y: f64) -> f64 {
            x.hypot(y)
        }

        fn frexp(x: f64, e: *mut i32) -> f64 {
            if x == 0.0 || !x.is_finite() {
                *e = 0;
                return x;
            }
            let (y, k) = if x.abs() < f64::MIN_POSITIVE {
                (x * 2f64.powi(54), 54)
            } else {
                (x, 0)
            };
            let b = y.to_bits();
            *e = (b >> 52 & 0x7ff) as i32 - 1022 - k;
            f64::from_bits(b & !(0x7ff << 52) | 1022 << 52)
        }

        fn isxdigit(c: i32) -> i32 {
            (isdigit(c) != 0 || (97..103).contains(&(c | 32))) as i32
        }

        fn strspn(s: *const u8, set: *const u8) -> usize {
            let mut i = 0;
            while *s.add(i) != 0 && strchr(set, *s.add(i) as i32) != 0 {
                i += 1;
            }
            i
        }

        fn strcspn(s: *const u8, set: *const u8) -> usize {
            let mut i = 0;
            while *s.add(i) != 0 && strchr(set, *s.add(i) as i32) == 0 {
                i += 1;
            }
            i
        }

        fn strpbrk(s: *const u8, set: *const u8) -> usize {
            let i = strcspn(s, set);
            if *s.add(i) == 0 {
                0
            } else {
                s as usize + i
            }
        }

        fn strtok(s: *mut u8, set: *const u8) -> *mut u8 {
            thread_local! {
                static P: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
            }
            let mut p = if s.is_null() { P.get() as *mut u8 } else { s };
            if p.is_null() {
                return p;
            }
            p = p.add(strspn(p, set));
            if *p == 0 {
                P.set(0);
                return std::ptr::null_mut();
            }
            let e = p.add(strcspn(p, set));
            if *e == 0 {
                P.set(0)
            } else {
                *e = 0;
                P.set(e as usize + 1)
            }
            p
        }

        fn mbrlen(s: *const u8, n: usize, st: usize) -> isize {
            mbrtowc(std::ptr::null_mut(), s, n, st)
        }

        fn system(s: *const u8) -> i32 {
            -1
        }

        fn _wassert(m: *const u16, f: *const u16, l: u32) {
            flush_all();
            eprintln!("Assertion failed: {}, file {}, line {l}", wstr(m), wstr(f));
            sys::_exit(3)
        }

        fn _access(n: *const u8, m: i32) -> i32 {
            if files::host(&astr(n)).exists() {
                0
            } else {
                *_errno() = 2;
                -1
            }
        }

        fn _chdir(n: *const u8) -> i32 {
            if std::env::set_current_dir(files::host(&astr(n))).is_ok() {
                0
            } else {
                *_errno() = 2;
                -1
            }
        }

        fn _mkdir(n: *const u8) -> i32 {
            match std::fs::create_dir(files::host(&astr(n))) {
                Ok(()) => 0,
                Err(error) => {
                    *_errno() = error.raw_os_error().unwrap_or(2);
                    -1
                }
            }
        }

        fn _getcwd(b: *mut u8, n: i32) -> *mut u8 {
            let path = files::win_path(&std::env::current_dir().unwrap_or("/".into()));
            let (byte, number) = if b.is_null() {
                (sys::malloc(path.len() + 1) as *mut u8, path.len() as u32 + 1)
            } else {
                (b, n as u32)
            };
            if put_ansi(&path, byte, number) > number {
                *_errno() = 34;
                return std::ptr::null_mut();
            }
            byte
        }

        fn _fullpath(b: *mut u8, p: *const u8, n: usize) -> *mut u8 {
            let full = files::full(&astr(p));
            let (byte, number) = if b.is_null() {
                (sys::malloc(full.len() + 1) as *mut u8, full.len() as u32 + 1)
            } else {
                (b, n as u32)
            };
            if put_ansi(&full, byte, number) > number {
                *_errno() = 34;
                return std::ptr::null_mut();
            }
            byte
        }

        fn _stat64i32(n: *const u8, o: usize) -> i32 {
            use std::os::unix::fs::MetadataExt;
            let Ok(info) = std::fs::metadata(files::host(&astr(n))) else {
                *_errno() = 2;
                return -1;
            };
            std::ptr::write_bytes(o as *mut u8, 0, 48);
            write_at(o + 6, info.mode() as u16);
            write_at(o + 8, 1u16);
            write_at(o + 20, info.len() as i32);
            write_at(o + 24, info.atime());
            write_at(o + 32, info.mtime());
            write_at(o + 40, info.ctime());
            0
        }

        fn _findfirst64(n: *const u8, o: usize) -> usize {
            let mut w = wide(&astr(n));
            w.push(0);
            let mut d = [0u32; 148];
            let h = files::FindFirstFileW(w.as_ptr(), d.as_mut_ptr() as usize);
            if h == !0 {
                *_errno() = 2;
            } else {
                found(d.as_ptr() as usize, o);
            }
            h
        }

        fn _findnext64(h: usize, o: usize) -> i32 {
            let mut d = [0u32; 148];
            if files::FindNextFileW(h, d.as_mut_ptr() as usize) == 0 {
                *_errno() = 2;
                return -1;
            }
            found(d.as_ptr() as usize, o);
            0
        }

        fn _findclose(h: usize) -> i32 {
            files::FindClose(h) - 1
        }

        fn fmod(x: f64, y: f64) -> f64 {
            x % y
        }

        fn fmodf(x: f32, y: f32) -> f32 {
            x % y
        }

        fn abs(x: i32) -> i32 {
            x.wrapping_abs()
        }

        fn __acrt_iob_func(i: u32) -> usize {
            std_files()[i as usize]
        }

        fn fopen(n: *const u8, m: *const u8) -> *mut CFile {
            open_c(&astr(n), &astr(m))
        }

        fn _wfopen(n: *const u16, m: *const u16) -> *mut CFile {
            open_c(&wstr(n), &wstr(m))
        }

        fn fopen_s(o: *mut *mut CFile, n: *const u8, m: *const u8) -> i32 {
            *o = fopen(n, m);
            if (*o).is_null() {
                *_errno()
            } else {
                0
            }
        }

        fn fclose(file: *mut CFile) -> i32 {
            if file.is_null() {
                return -1;
            }
            locked(file, |f| f.flush());
            OPEN.lock().unwrap().retain(|x| *x != file as usize);
            if (*file).fd > 2 {
                sys::close((*file).fd);
                drop(Box::from_raw(file));
            }
            0
        }

        fn fflush(f: *mut CFile) -> i32 {
            if f.is_null() {
                flush_all();
            } else {
                locked(f, |f| f.flush());
            }
            0
        }

        fn setvbuf(f: *mut CFile, b: usize, m: i32, n: usize) -> i32 {
            locked(f, |file| {
                file.flush();
                if m == 4 {
                    file.tty = true;
                }
            });
            0
        }

        fn fwrite(byte: *const u8, s: usize, count: usize, f: *mut CFile) -> usize {
            locked(f, |file| {
                file.put(std::slice::from_raw_parts(byte, s * count));
                if file.err {
                    0
                } else {
                    count
                }
            })
        }

        fn fread(byte: *mut u8, s: usize, count: usize, f: *mut CFile) -> usize {
            if s == 0 {
                return 0;
            }
            locked(f, |file| {
                let mut k = 0;
                while k < s * count {
                    if file.pos < file.inp.len() {
                        let position = (file.inp.len() - file.pos).min(s * count - k);
                        std::ptr::copy_nonoverlapping(file.inp.as_ptr().add(file.pos), byte.add(k), position);
                        file.pos += position;
                        k += position;
                    } else {
                        match file.getc() {
                            Some(letter) => {
                                *byte.add(k) = letter;
                                k += 1;
                            }
                            None => break,
                        }
                    }
                }
                k / s
            })
        }

        fn fgets(byte: *mut u8, count: i32, f: *mut CFile) -> *mut u8 {
            locked(f, |file| {
                let mut i = 0;
                while i < count - 1 {
                    match file.getc() {
                        Some(letter) => {
                            *byte.add(i as usize) = letter;
                            i += 1;
                            if letter == b'\n' {
                                break;
                            }
                        }
                        None => break,
                    }
                }
                if i == 0 {
                    return std::ptr::null_mut();
                }
                *byte.add(i as usize) = 0;
                byte
            })
        }

        fn fgetc(f: *mut CFile) -> i32 {
            locked(f, |f| f.getc().map_or(-1, |c| c as i32))
        }

        fn getc(f: *mut CFile) -> i32 {
            fgetc(f)
        }

        fn ungetc(c: i32, f: *mut CFile) -> i32 {
            if c < 0 {
                return -1;
            }
            locked(f, |file| {
                if file.pos > 0 {
                    file.pos -= 1;
                    file.inp[file.pos] = c as u8;
                } else {
                    file.inp.insert(0, c as u8);
                }
                file.eof = false;
            });
            c
        }

        fn fputc(c: i32, f: *mut CFile) -> i32 {
            locked(f, |f| f.put(&[c as u8]));
            c & 255
        }

        fn putchar(c: i32) -> i32 {
            fputc(c, std_files()[1] as *mut CFile)
        }

        fn fputs(s: *const u8, f: *mut CFile) -> i32 {
            locked(f, |f| f.put(std::slice::from_raw_parts(s, slen(s))));
            0
        }

        fn puts(s: *const u8) -> i32 {
            let file = std_files()[1] as *mut CFile;
            locked(file, |f| {
                f.put(std::slice::from_raw_parts(s, slen(s)));
                f.put(b"\n");
            });
            0
        }

        fn _fseeki64(f: *mut CFile, o: i64, w: i32) -> i32 {
            locked(f, |file| {
                file.flush();
                let o = if w == 1 {
                    o - (file.inp.len() - file.pos) as i64
                } else {
                    o
                };
                file.inp.clear();
                file.pos = 0;
                file.eof = false;
                if sys::lseek(file.fd, o, w) < 0 {
                    -1
                } else {
                    0
                }
            })
        }

        fn fseek(f: *mut CFile, o: i32, w: i32) -> i32 {
            _fseeki64(f, o as i64, w)
        }

        fn _ftelli64(f: *mut CFile) -> i64 {
            locked(f, |f| {
                f.flush();
                sys::lseek(f.fd, 0, 1) - (f.inp.len() - f.pos) as i64
            })
        }

        fn ftell(f: *mut CFile) -> i32 {
            _ftelli64(f) as i32
        }

        fn rewind(f: *mut CFile) {
            _fseeki64(f, 0, 0);
            (*f).err = false;
        }

        fn feof(f: *mut CFile) -> i32 {
            (*f).eof as i32
        }

        fn ferror(f: *mut CFile) -> i32 {
            (*f).err as i32
        }

        fn _fileno(f: *mut CFile) -> i32 {
            (*f).fd
        }

        fn _isatty(fd: i32) -> i32 {
            sys::isatty(fd)
        }

        fn _lock_file(f: *mut CFile) {
            kernel::lock(f as usize + std::mem::offset_of!(CFile, section))
        }

        fn _unlock_file(f: *mut CFile) {
            kernel::unlock(f as usize + std::mem::offset_of!(CFile, section))
        }

        fn remove(n: *const u8) -> i32 {
            if std::fs::remove_file(files::host(&astr(n))).is_ok() {
                0
            } else {
                *_errno() = 2;
                -1
            }
        }

        fn rename(a: *const u8, b: *const u8) -> i32 {
            if std::fs::rename(files::host(&astr(a)), files::host(&astr(b))).is_ok() {
                0
            } else {
                *_errno() = 2;
                -1
            }
        }

        fn __stdio_common_vfprintf(
            o: u64,
            f: *mut CFile,
            s: *const u8,
            l: usize,
            va: *const u64,
        ) -> i32 {
            let t = narrow_fmt(s, va);
            locked(f, |f| f.put(&t));
            t.len() as i32
        }

        fn __stdio_common_vfwprintf(
            o: u64,
            f: *mut CFile,
            s: *const u16,
            l: usize,
            va: *const u64,
        ) -> i32 {
            let t = wide_fmt(s, va);
            locked(f, |f| f.put(String::from_utf16_lossy(&t).as_bytes()));
            t.len() as i32
        }

        fn __stdio_common_vsprintf(
            o: u64,
            b: *mut u8,
            n: usize,
            s: *const u8,
            l: usize,
            va: *const u64,
        ) -> i32 {
            into_buf(&narrow_fmt(s, va), b, n, o)
        }

        fn __stdio_common_vsprintf_s(
            o: u64,
            b: *mut u8,
            n: usize,
            s: *const u8,
            l: usize,
            va: *const u64,
        ) -> i32 {
            let bytes = narrow_fmt(s, va);
            if bytes.len() >= n {
                *b = 0;
                return -1;
            }
            into_buf(&bytes, b, n, o)
        }

        fn __stdio_common_vsnprintf_s(
            o: u64,
            b: *mut u8,
            n: usize,
            max: usize,
            s: *const u8,
            l: usize,
            va: *const u64,
        ) -> i32 {
            let mut bytes = narrow_fmt(s, va);
            let cut = bytes.len() > max.min(n - 1);
            bytes.truncate(max.min(n - 1));
            into_buf(&bytes, b, n, o);
            if cut {
                -1
            } else {
                bytes.len() as i32
            }
        }

        fn __stdio_common_vswprintf(
            o: u64,
            b: *mut u16,
            n: usize,
            s: *const u16,
            l: usize,
            va: *const u64,
        ) -> i32 {
            into_buf(&wide_fmt(s, va), b, n, o)
        }

        fn __stdio_common_vsscanf(
            o: u64,
            b: *const u8,
            n: usize,
            s: *const u8,
            l: usize,
            va: *const usize,
        ) -> i32 {
            scan(
                std::slice::from_raw_parts(b, strnlen(b, n)),
                std::slice::from_raw_parts(s, slen(s)),
                va,
            )
        }
    }
}

use plain::_errno;

thread_local! {
    static SEED: std::cell::Cell<u32> = const { std::cell::Cell::new(1) };
}

pub fn table(v: &mut std::collections::HashMap<&'static str, usize>) {
    maths::table(v);
    plain::table(v);
}
