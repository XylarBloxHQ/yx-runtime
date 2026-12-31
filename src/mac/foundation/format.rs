use std::ffi::c_int;

use super::*;
use crate::mac::cpu::arguments::variadic_function;

extern "C" {
    fn snprintf(b: *mut u8, n: usize, f: *const u8, ...) -> c_int;
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Int,
    Float,
    Long,
}

#[derive(Clone, Copy, Default)]
enum Size {
    #[default]
    No,
    Fixed(i32),
    Arg(usize),
}

struct Spec {
    arg: usize,
    flags: String,
    width: Size,
    prec: Option<Size>,
    long: u8,
    conv: u8,
}

pub unsafe fn format(f: &Chars, var_args: VarArgs) -> Body {
    let mut out = Body::default();
    let count = f.len();
    let at = |i: usize| if i < count { f.unit_at(i) } else { 0 };
    let mut i = 0;

    let mut parts: Vec<(usize, usize, Option<Spec>)> = vec![];
    let mut kinds: Vec<Kind> = vec![];
    let mut next = 0;
    while i < count {
        let a = i;
        while i < count && f.unit_at(i) != 37 {
            i += 1;
        }
        let lit = (a, i - a);
        if i >= count {
            parts.push((lit.0, lit.1, None));
            break;
        }
        i += 1;
        let num = |i: &mut usize| {
            let mut v = 0usize;
            let s = *i;
            while (48..58).contains(&at(*i)) {
                v = (v * 10 + at(*i) as usize - 48).min(1 << 24);
                *i += 1;
            }
            if *i > s {
                Some(v)
            } else {
                None
            }
        };
        let mut spec = Spec {
            arg: usize::MAX,
            flags: String::new(),
            width: Size::No,
            prec: None,
            long: 0,
            conv: 0,
        };
        let back = i;
        if let Some(v) = num(&mut i) {
            if at(i) == 36 && v > 0 {
                spec.arg = v - 1;
                i += 1;
            } else {
                i = back;
            }
        }
        while matches!(at(i), 32 | 35 | 39 | 43 | 45 | 48) {
            spec.flags.push(at(i) as u8 as char);
            i += 1;
        }
        let mut set = |k: &mut Vec<Kind>, at: usize, kind: Kind| {
            let at = if at == usize::MAX {
                next += 1;
                next - 1
            } else {
                at
            };
            if at < 4096 {
                while k.len() <= at {
                    k.push(Kind::Int);
                }
                k[at] = kind;
            }
            at
        };
        let mut star = |i: &mut usize, k: &mut Vec<Kind>| {
            *i += 1;
            let b = *i;
            let p = num(i).filter(|v| *v > 0 && at(*i) == 36);
            if p.is_some() {
                *i += 1;
            } else {
                *i = b;
            }
            Size::Arg(set(k, p.map_or(usize::MAX, |v| v - 1), Kind::Int))
        };
        if at(i) == 42 {
            spec.width = star(&mut i, &mut kinds);
        } else if let Some(v) = num(&mut i) {
            spec.width = Size::Fixed(v as i32);
        }
        if at(i) == 46 {
            i += 1;
            spec.prec = Some(if at(i) == 42 {
                star(&mut i, &mut kinds)
            } else {
                Size::Fixed(num(&mut i).unwrap_or(0) as i32)
            });
        }
        loop {
            match at(i) as u8 {
                b'h' => spec.long = if spec.long == b'h' { b'H' } else { b'h' },
                b'l' | b'q' | b'z' | b't' | b'j' => spec.long = b'l',
                b'L' => spec.long = b'L',
                _ => break,
            }
            i += 1;
        }
        if i >= count {
            parts.push((lit.0, lit.1, None));
            break;
        }
        spec.conv = if at(i) < 128 { at(i) as u8 } else { b'?' };
        i += 1;
        let kind = match spec.conv {
            b'%' | b'?' => None,
            b'f' | b'F' | b'e' | b'E' | b'g' | b'G' | b'a' | b'A' => Some(if spec.long == b'L' {
                Kind::Long
            } else {
                Kind::Float
            }),
            b'@' | b'd' | b'i' | b'D' | b'u' | b'U' | b'x' | b'X' | b'o' | b'O' | b'c' | b'C'
            | b's' | b'S' | b'p' | b'n' => Some(Kind::Int),
            _ => None,
        };
        if let Some(k) = kind {
            spec.arg = set(&mut kinds, spec.arg, k);
        }
        parts.push((lit.0, lit.1, Some(spec)));
    }
    let vals: Vec<u64> = kinds
        .iter()
        .map(|kind| match kind {
            Kind::Int => var_args.int() as u64,
            Kind::Float => var_args.float().to_bits(),
            Kind::Long => var_args.long().to_bits(),
        })
        .collect();
    let size = |s: Size| match s {
        Size::No => 0,
        Size::Fixed(v) => v,
        Size::Arg(i) => vals.get(i).map_or(0, |v| *v as i32),
    };
    for (a, len, s) in parts {
        if len > 0 {
            out.push(&f.cut(a, len));
        }
        let Some(mut s) = s else { continue };
        if s.conv == b'%' {
            out.push_str("%");
            continue;
        }
        let Some(value) = vals.get(s.arg).copied() else {
            if s.conv > 32 {
                out.push_str(&(s.conv as char).to_string());
            }
            continue;
        };
        let mut width = size(s.width);
        if width < 0 {
            s.flags.push('-');
            width = -width;
        }
        let prec = s.prec.map(size).filter(|p| *p >= 0);
        let object = value as usize;
        let piece: Chars = match s.conv {
            b'@' => {
                let d = if object == 0 {
                    cfstr("(null)")
                } else if is!(object, "NSString") {
                    object
                } else {
                    msg!(object, "description", () -> Id)
                };
                if d == 0 {
                    Chars::A(b"(null)")
                } else {
                    chars(d)
                }
            }
            b's' if s.long == b'l' => Chars::O(if object == 0 {
                wide("(null)")
            } else {
                let max = prec.map_or(usize::MAX, |p| p as usize);
                let mut w = vec![];
                for k in 0..max {
                    let c: u32 = read_at(object + k * 4);
                    if c == 0 {
                        break;
                    }
                    let mut b = [0; 2];
                    w.extend_from_slice(
                        char::from_u32(c).unwrap_or('\u{fffd}').encode_utf16(&mut b),
                    );
                }
                w
            }),
            b's' => {
                if object == 0 {
                    Chars::A(b"(null)")
                } else {
                    let max = prec.map_or(usize::MAX, |p| p as usize);
                    let mut l = 0;
                    while l < max && read_at::<u8>(object + l) != 0 {
                        l += 1;
                    }
                    let bytes = raw(object, l);
                    if bytes.is_ascii() {
                        Chars::A(bytes)
                    } else {
                        Chars::O(
                            decode(bytes, 4)
                                .or_else(|| decode(bytes, 30))
                                .map_or(vec![], |b| b.chars().wide()),
                        )
                    }
                }
            }
            b'S' => {
                if object == 0 {
                    Chars::A(b"(null)")
                } else {
                    let max = prec.map_or(usize::MAX, |p| p as usize);
                    let mut w = vec![];
                    while w.len() < max && read_at::<u16>(object + w.len() * 2) != 0 {
                        w.push(read_at(object + w.len() * 2));
                    }
                    Chars::O(w)
                }
            }
            b'C' => Chars::O(vec![value as u16]),
            b'c' => Chars::O(if s.long == b'l' {
                vec![value as u16]
            } else {
                decode(&[value as u8], 30).unwrap().chars().wide()
            }),
            b'n' => continue,
            letter => {
                let mut spec = String::from("%");
                spec.push_str(&s.flags);
                if width > 0 {
                    spec.push_str(&width.to_string());
                }
                if let Some(p) = prec {
                    spec.push_str(&format!(".{p}"));
                }
                let mut small = [0u8; 80];
                let mut big = vec![];
                let float = b"fFeEgGaA".contains(&letter);
                let v = if float {
                    value
                } else {
                    match (letter, s.long) {
                        (b'D' | b'U' | b'O', _) => value,
                        (b'd' | b'i', 0) => value as i32 as u64,
                        (b'd' | b'i', b'h') => value as i16 as u64,
                        (b'd' | b'i', b'H') => value as i8 as u64,
                        (b'p', _) => value,
                        (_, 0) => value as u32 as u64,
                        (_, b'h') => value as u16 as u64,
                        (_, b'H') => value as u8 as u64,
                        _ => value,
                    }
                };
                if float {
                    spec.push(letter as char);
                } else if letter == b'p' {
                    if v == 0 {
                        spec = format!(
                            "%{}{}s",
                            if s.flags.contains('-') { "-" } else { "" },
                            if width > 0 {
                                width.to_string()
                            } else {
                                String::new()
                            }
                        );
                    } else {
                        spec.push('p');
                    }
                } else {
                    spec.push_str("ll");
                    spec.push(match letter {
                        b'D' => 'd',
                        b'U' => 'u',
                        b'O' => 'o',
                        c => c as char,
                    });
                }
                spec.push('\0');
                let print = |bytes: &mut [u8]| {
                    if float {
                        snprintf(
                            bytes.as_mut_ptr(),
                            bytes.len(),
                            spec.as_ptr(),
                            f64::from_bits(v),
                        )
                    } else if letter == b'p' && v == 0 {
                        snprintf(
                            bytes.as_mut_ptr(),
                            bytes.len(),
                            spec.as_ptr(),
                            c"0x0".as_ptr(),
                        )
                    } else {
                        snprintf(bytes.as_mut_ptr(), bytes.len(), spec.as_ptr(), v)
                    }
                    .max(0) as usize
                };
                let n = print(&mut small);
                if n < small.len() {
                    out.push(&Chars::A(&small[..n]));
                } else {
                    big.resize(n + 1, 0);
                    print(&mut big);
                    out.push(&Chars::A(&big[..n]));
                }
                continue;
            }
        };
        let piece = match prec {
            Some(p) if (p as usize) < piece.len() && s.conv == b'@' => {
                let p = p as usize;
                piece.cut(0, p)
            }
            _ => piece.cut(0, piece.len()),
        };
        let pad = (width as usize).saturating_sub(piece.len());
        if pad > 0 && !s.flags.contains('-') {
            out.push_str(&" ".repeat(pad));
        }
        out.push(&piece);
        if pad > 0 && s.flags.contains('-') {
            out.push_str(&" ".repeat(pad));
        }
    }
    out
}

unsafe fn checked(f: Id, var_args: VarArgs) -> Body {
    if f == 0 {
        raise(
            "NSInvalidArgumentException",
            "-[NSString initWithFormat:]: nil format",
        );
    }
    format(&chars(f), var_args)
}

unsafe fn init(me: Id, body: Body) -> Id {
    let object = make(body);
    let mutable = msg!(me, "classForCoder", () -> Class) == cls!("NSMutableString");
    if mutable {
        msg!(me, "setString:", (Id) -> (), object);
        objc_release(object);
        me
    } else {
        objc_release(me);
        object
    }
}

unsafe fn fresh(class: Class, b: Body) -> Id {
    let object = body(b);
    if class == cls!("NSString") {
        return object;
    }
    auto(msg!(object, "mutableCopyWithZone:", (usize) -> Id, 0))
}

unsafe fn log(f: Id, var_args: VarArgs) {
    extern "C" {
        fn localtime_r(t: *const i64, o: *mut [i32; 14]) -> usize;
    }
    let elapsed = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap();
    let mut m = [0i32; 14];
    localtime_r(&(elapsed.as_secs() as i64), &mut m);
    let body = checked(f, var_args);
    let name = crate::mac::images().first().map_or(String::new(), |m| {
        m.path.file_name().unwrap().to_string_lossy().into_owned()
    });
    let mut line = format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03} {name}[{}:{}] {}",
        m[5] + 1900,
        m[4] + 1,
        m[3],
        m[2],
        m[1],
        m[0],
        elapsed.subsec_millis(),
        crate::sys::getpid(),
        crate::sys::gettid(),
        body.chars().str()
    );
    if !line.ends_with('\n') {
        line.push('\n');
    }
    let _ = std::io::Write::write_all(&mut std::io::stderr(), line.as_bytes());
}

crate::variadic! { register_more,
    NSString {
        + "stringWithFormat:" "@@:@"
        fn(me: Id, s: Sel, f: Id; va) -> Id {
            fresh(me, checked(f, va))
        }

        + "localizedStringWithFormat:" "@@:@"
        fn(me: Id, s: Sel, f: Id; va) -> Id {
            fresh(me, checked(f, va))
        }

        - "initWithFormat:" "@@:@"
        fn(me: Id, s: Sel, f: Id; va) -> Id {
            init(me, checked(f, va))
        }

        - "initWithFormat:locale:" "@@:@@"
        fn(me: Id, s: Sel, f: Id, l: Id; va) -> Id {
            init(me, checked(f, va))
        }

        - "initWithFormat:arguments:" "@@:@[1{__va_list_tag=II^v^v}]"
        fn(me: Id, s: Sel, f: Id, a: usize; va) -> Id {
            init(me, checked(f, VarArgs::from_list(a)))
        }

        - "initWithFormat:locale:arguments:" "@@:@@[1{__va_list_tag=II^v^v}]"
        fn(me: Id, s: Sel, f: Id, l: Id, a: usize; va) -> Id {
            init(me, checked(f, VarArgs::from_list(a)))
        }

        - "stringByAppendingFormat:" "@@:@"
        fn(me: Id, s: Sel, f: Id; va) -> Id {
            let mut b = Body::from_chars(&chars(me));
            b.push(&checked(f, va).chars());
            body(b)
        }
    }
    NSMutableString {
        - "appendFormat:" "v@:@"
        fn(me: Id, s: Sel, f: Id; va) {
            let t = body(checked(f, va));
            msg!(me, "appendString:", (Id) -> (), t);
        }
    }
}

variadic_function! {
    fn ns_log, ns_log_list(f: Id; list) {
        log(f, list)
    }
}

unsafe extern "C" fn ns_logv(f: Id, a: usize) {
    log(f, VarArgs::from_list(a))
}

variadic_function! {
    fn cf_format, cf_format_list(_a: Id, _o: Id, f: Id; list) -> Id {
        make(checked(f, list))
    }
}

unsafe extern "C" fn cf_formatv(_a: Id, _o: Id, f: Id, a: usize) -> Id {
    make(checked(f, VarArgs::from_list(a)))
}

variadic_function! {
    fn cf_append, cf_append_list(s: Id, _o: Id, f: Id; list) {
        let t = body(checked(f, list));
        msg!(s, "appendString:", (Id) -> (), t);
    }
}

unsafe extern "C" fn cf_appendv(s: Id, _o: Id, f: Id, a: usize) {
    let t = body(checked(f, VarArgs::from_list(a)));
    msg!(s, "appendString:", (Id) -> (), t);
}

pub fn list(map: &mut HashMap<&'static str, usize>) {
    for (name, f) in [
        ("NSLog", ns_log as *const () as usize),
        ("NSLogv", ns_logv as *const () as usize),
        ("CFStringCreateWithFormat", cf_format as *const () as usize),
        (
            "CFStringCreateWithFormatAndArguments",
            cf_formatv as *const () as usize,
        ),
        ("CFStringAppendFormat", cf_append as *const () as usize),
        (
            "CFStringAppendFormatAndArguments",
            cf_appendv as *const () as usize,
        ),
    ] {
        map.insert(name, f);
    }
}
