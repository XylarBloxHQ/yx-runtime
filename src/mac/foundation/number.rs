use std::cell::{Cell, UnsafeCell};

use super::*;

#[derive(Clone, Copy, Debug)]
pub enum Num {
    I(i64),
    U(u64),
    D(f64),
}

pub struct NumVars(Cell<(Num, u8)>);

impl Default for NumVars {
    fn default() -> Self {
        NumVars(Cell::new((Num::I(0), b'i')))
    }
}

#[derive(Default)]
pub struct ValVars(UnsafeCell<(Vec<u8>, Vec<u8>)>);

pub(super) unsafe fn make_num(number: Num, t: u8) -> Id {
    static SMALL: [AtomicUsize; 64] = [const { AtomicUsize::new(0) }; 64];
    if let (Num::I(value @ -1..=62), b'q' | b'i') = (number, t) {
        let c = &SMALL[(value + 1) as usize];
        if t == b'q' {
            let o = c.load(Acquire);
            if o != 0 {
                return o;
            }
            let object = create(cls!("__NSCFNumber"));
            ivars::<NumVars>(object).0.set((number, t));
            return match c.compare_exchange(0, object, AcqRel, Acquire) {
                Ok(_) => object,
                Err(p) => {
                    objc_release(object);
                    p
                }
            };
        }
    }
    let o = create(cls!("__NSCFNumber"));
    ivars::<NumVars>(o).0.set((number, t));
    auto(o)
}

pub fn number(v: f64) -> Id {
    unsafe { make_num(Num::D(v), b'd') }
}

pub fn integer(v: i64) -> Id {
    unsafe { make_num(Num::I(v), b'q') }
}

pub fn unsigned(v: u64) -> Id {
    unsafe { make_num(Num::U(v), b'Q') }
}

pub fn boolean(v: bool) -> Id {
    static B: OnceLock<[Id; 2]> = OnceLock::new();
    B.get_or_init(|| unsafe {
        [false, true].map(|v| {
            let o = create(class("__NSCFBoolean"));
            ivars::<NumVars>(o).0.set((Num::I(v as i64), b'c'));
            o
        })
    })[v as usize]
}

unsafe fn val(o: Id) -> Num {
    num(o).map_or(Num::I(0), |n| n.0)
}

pub unsafe fn num(object: Id) -> Option<(Num, u8)> {
    if let Some(n) = try_ivars::<NumVars>(object) {
        return Some(n.0.get());
    }
    if object == 0 {
        return None;
    }

    let c = isa(object);
    if c == cls!("NSConstantIntegerNumber") {
        let value: i64 = read_at(object + 16);
        let t: u8 = read_at(read_at::<usize>(object + 8));
        return Some((
            if t == b'Q' {
                Num::U(value as u64)
            } else {
                Num::I(value)
            },
            match t {
                b'C' => b's',
                b'S' => b'i',
                b'I' | b'L' | b'l' => b'q',
                t => t,
            },
        ));
    }
    if c == cls!("NSConstantDoubleNumber") {
        Some((Num::D(read_at(object + 8)), b'd'))
    } else if c == cls!("NSConstantFloatNumber") {
        Some((Num::D(read_at::<f32>(object + 8) as f64), b'f'))
    } else {
        None
    }
}

impl Num {
    pub fn as_f64(self) -> f64 {
        match self {
            Num::I(v) => v as f64,
            Num::U(v) => v as f64,
            Num::D(v) => v,
        }
    }

    pub fn as_i64(self) -> i64 {
        match self {
            Num::I(v) => v,
            Num::U(v) => v as i64,
            Num::D(v) => v as i64,
        }
    }

    pub fn as_u64(self) -> u64 {
        match self {
            Num::I(v) => v as u64,
            Num::U(v) => v,
            Num::D(v) if v < 0.0 => v as i64 as u64,
            Num::D(v) => v as u64,
        }
    }

    pub fn cmp(self, number: Num) -> std::cmp::Ordering {
        let w = |n: Num| match n {
            Num::I(v) => Some(v as i128),
            Num::U(v) => Some(v as i128),
            Num::D(_) => None,
        };
        match (w(self), w(number)) {
            (Some(a), Some(b)) => a.cmp(&b),
            (Some(a), None) => order(a, number.as_f64()),
            (None, Some(b)) => order(b, self.as_f64()).reverse(),
            _ => self
                .as_f64()
                .partial_cmp(&number.as_f64())
                .unwrap_or(std::cmp::Ordering::Equal),
        }
    }
}

fn order(a: i128, b: f64) -> std::cmp::Ordering {
    use std::cmp::Ordering::*;
    if b.is_nan() {
        return Greater;
    }
    let time = b.trunc();
    if time.abs() > 1e30 {
        return if time > 0.0 { Less } else { Greater };
    }
    a.cmp(&(time as i128)).then(if b > time {
        Less
    } else if b < time {
        Greater
    } else {
        Equal
    })
}

pub fn show(value: f64, single: bool) -> String {
    if value.is_nan() {
        return "nan".into();
    }
    if value.is_infinite() {
        return if value > 0.0 { "inf" } else { "-inf" }.into();
    }
    if value == 0.0 {
        return if value.is_sign_negative() { "-0" } else { "0" }.into();
    }
    let text = if single {
        format!("{:e}", value as f32)
    } else {
        format!("{value:e}")
    };
    let (message, e) = text.split_once('e').unwrap();
    let error: i32 = e.parse().unwrap();
    let (sign, m) = message
        .strip_prefix('-')
        .map_or(("", message), |m| ("-", m));
    let d: String = m.chars().filter(|c| *c != '.').collect();
    let number = d.len() as i32;
    if error < -5 || error >= if single { 9 } else { 17 } {
        let rest = if number > 1 {
            format!("{}.{}", &d[..1], &d[1..])
        } else {
            d
        };
        return format!(
            "{sign}{rest}e{}{:02}",
            if error < 0 { '-' } else { '+' },
            error.abs()
        );
    }
    if error < 0 {
        format!("{sign}0.{}{d}", "0".repeat((-error - 1) as usize))
    } else if number <= error + 1 {
        format!("{sign}{d}{}", "0".repeat((error + 1 - number) as usize))
    } else {
        format!(
            "{sign}{}.{}",
            &d[..(error + 1) as usize],
            &d[(error + 1) as usize..]
        )
    }
}

pub unsafe fn number_text(object: Id) -> String {
    match num(object) {
        Some((Num::I(v), _)) => v.to_string(),
        Some((Num::U(v), _)) => v.to_string(),
        Some((Num::D(v), t)) => show(v, t == b'f'),
        None => String::new(),
    }
}

pub unsafe fn hash_num(number: Num) -> usize {
    let f = number.as_f64();
    if f == f.trunc() && f.abs() < 9e18 {
        (number.as_i64().unsigned_abs().wrapping_mul(2654435761)) as usize
    } else {
        let b = f.to_bits();
        (b ^ b >> 29).wrapping_mul(0x9e37_79b9) as usize
    }
}

unsafe fn fill(me: Id, number: Num, t: u8) -> Id {
    objc_release(me);
    objc_retain(if t == b'B' {
        boolean(number.as_i64() != 0)
    } else {
        make_num(number, t)
    })
}

unsafe fn read_cf(t: isize, p: usize) -> Option<(Num, u8)> {
    Some(match t {
        1 | 7 => (Num::I(read_at::<i8>(p) as i64), b'c'),
        2 | 8 => (Num::I(read_at::<i16>(p) as i64), b's'),
        3 | 9 => (Num::I(read_at::<i32>(p) as i64), b'i'),
        4 | 10 | 11 | 14 | 15 => (Num::I(read_at(p)), b'q'),
        5 | 12 => (Num::D(read_at::<f32>(p) as f64), b'f'),
        6 | 13 | 16 => (Num::D(read_at(p)), b'd'),
        _ => return None,
    })
}

unsafe fn typed(bytes: &[u8], p: usize) -> Option<(Num, u8)> {
    Some(match bytes {
        b"c" => (Num::I(read_at::<i8>(p) as i64), b'c'),
        b"C" => (Num::I(read_at::<u8>(p) as i64), b's'),
        b"s" => (Num::I(read_at::<i16>(p) as i64), b's'),
        b"S" => (Num::I(read_at::<u16>(p) as i64), b'i'),
        b"i" => (Num::I(read_at::<i32>(p) as i64), b'i'),
        b"I" => (Num::I(read_at::<u32>(p) as i64), b'q'),
        b"l" | b"q" => (Num::I(read_at(p)), b'q'),
        b"L" | b"Q" => (Num::U(read_at(p)), b'Q'),
        b"f" => (Num::D(read_at::<f32>(p) as f64), b'f'),
        b"d" => (Num::D(read_at(p)), b'd'),
        b"B" => (Num::I((read_at::<u8>(p) != 0) as i64), b'B'),
        _ => return None,
    })
}

pub fn type_size(t: &[u8]) -> (usize, usize) {
    let mut p = 0;
    size_at(t, &mut p)
}

fn size_at(bytes: &[u8], place: &mut usize) -> (usize, usize) {
    let letter = bytes.get(*place).copied().unwrap_or(0);
    *place += 1;
    let skip = |p: &mut usize, a: u8, byte: u8| {
        let mut d = 1;
        while d > 0 && *p < bytes.len() {
            if bytes[*p] == a {
                d += 1;
            } else if bytes[*p] == byte {
                d -= 1;
            }
            *p += 1;
        }
    };
    match letter {
        b'c' | b'C' | b'B' => (1, 1),
        b's' | b'S' => (2, 2),
        b'i' | b'I' | b'f' => (4, 4),
        b'l' | b'L' | b'q' | b'Q' | b'd' | b'*' | b'@' | b'#' | b':' => {
            if letter == b'@' && bytes.get(*place) == Some(&b'?') {
                *place += 1;
            }
            (8, 8)
        }
        b'D' => (16, 16),
        b'^' => {
            size_at(bytes, place);
            (8, 8)
        }
        b'r' | b'n' | b'N' | b'o' | b'O' | b'R' | b'V' => size_at(bytes, place),
        b'v' | b'?' => (0, 1),
        b'[' => {
            let mut n = 0;
            while bytes.get(*place).is_some_and(|c| c.is_ascii_digit()) {
                n = n * 10 + (bytes[*place] - 48) as usize;
                *place += 1;
            }
            let (s, a) = size_at(bytes, place);
            *place += 1;
            (n * s, a)
        }
        b'{' => {
            while *place < bytes.len() && bytes[*place] != b'=' && bytes[*place] != b'}' {
                *place += 1;
            }
            if bytes.get(*place) != Some(&b'=') {
                *place += 1;
                return (0, 1);
            }
            *place += 1;
            let (mut o, mut al) = (0usize, 1);
            while *place < bytes.len() && bytes[*place] != b'}' {
                let (s, a) = size_at(bytes, place);
                o = (o + a - 1) & !(a - 1);
                o += s;
                al = al.max(a);
            }
            *place += 1;
            ((o + al - 1) & !(al - 1), al)
        }
        b'(' => {
            skip(place, b'(', b')');
            (8, 8)
        }
        _ => (0, 1),
    }
}

pub(super) unsafe fn new_value(bytes: &[u8], data: &[u8]) -> Id {
    let o = create(cls!("__NSConcreteValue"));
    *ivars::<ValVars>(o).0.get() = (bytes.to_vec(), {
        let mut v = data.to_vec();
        v.push(0);
        v
    });
    auto(o)
}

unsafe fn value_as<T: Copy + Default>(me: Id) -> T {
    let mut v = T::default();
    msg!(me, "getValue:", (*mut T) -> (), &mut v);
    v
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Pair(pub f64, pub f64);

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Quad(pub f64, pub f64, pub f64, pub f64);

unsafe fn as_bytes<T>(v: &T) -> &[u8] {
    std::slice::from_raw_parts(v as *const T as *const u8, std::mem::size_of::<T>())
}

crate::classes! {
    class NSValue: NSObject [()] {
        + "valueWithBytes:objCType:" "@@:r^vr*"
        fn(me: Id, s: Sel, p: usize, t: *const u8) -> Id {
            let t = raw(t as usize, slen(t));
            new_value(raw(p, type_size(t).0), t)
        }

        + "value:withObjCType:" "@@:r^vr*"
        fn(me: Id, s: Sel, p: usize, t: *const u8) -> Id {
            let t = raw(t as usize, slen(t));
            new_value(raw(p, type_size(t).0), t)
        }

        + "valueWithPointer:" "@@:r^v"
        fn(me: Id, s: Sel, p: usize) -> Id {
            new_value(&p.to_le_bytes(), b"^v")
        }

        + "valueWithNonretainedObject:" "@@:@"
        fn(me: Id, s: Sel, p: usize) -> Id {
            new_value(&p.to_le_bytes(), b"@")
        }

        + "valueWithRange:" "@@:{_NSRange=QQ}"
        fn(me: Id, s: Sel, r: Range) -> Id {
            new_value(as_bytes(&r), b"{_NSRange=QQ}")
        }

        + "valueWithPoint:" "@@:{CGPoint=dd}"
        fn(me: Id, s: Sel, r: Pair) -> Id {
            new_value(as_bytes(&r), b"{CGPoint=dd}")
        }

        + "valueWithSize:" "@@:{CGSize=dd}"
        fn(me: Id, s: Sel, r: Pair) -> Id {
            new_value(as_bytes(&r), b"{CGSize=dd}")
        }

        + "valueWithRect:" "@@:{CGRect={CGPoint=dd}{CGSize=dd}}"
        fn(me: Id, s: Sel, r: Quad) -> Id {
            new_value(as_bytes(&r), b"{CGRect={CGPoint=dd}{CGSize=dd}}")
        }

        + "valueWithEdgeInsets:" "@@:{NSEdgeInsets=dddd}"
        fn(me: Id, s: Sel, r: Quad) -> Id {
            new_value(as_bytes(&r), b"{NSEdgeInsets=dddd}")
        }

        - "initWithBytes:objCType:" "@@:r^vr*"
        fn(me: Id, s: Sel, p: usize, t: *const u8) -> Id {
            let bytes = raw(t as usize, slen(t));
            objc_release(me);
            objc_retain(match typed(bytes, p).filter(|_| is!(me, "NSNumber")) {
                Some((n, t)) => make_num(n, t),
                None => new_value(raw(p, type_size(bytes).0), bytes),
            })
        }

        - "getValue:size:" "v@:^vQ"
        fn(me: Id, s: Sel, p: usize, n: usize) {
            msg!(me, "getValue:", (usize) -> (), p)
        }

        - "pointerValue" "^v@:"
        fn(me: Id, s: Sel) -> usize {
            value_as(me)
        }

        - "nonretainedObjectValue" "@@:"
        fn(me: Id, s: Sel) -> usize {
            value_as(me)
        }

        - "rangeValue" "{_NSRange=QQ}@:"
        fn(me: Id, s: Sel) -> Range {
            let v: (usize, usize) = value_as(me);
            Range { at: v.0, length: v.1 }
        }

        - "pointValue" "{CGPoint=dd}@:"
        fn(me: Id, s: Sel) -> Pair {
            value_as(me)
        }

        - "sizeValue" "{CGSize=dd}@:"
        fn(me: Id, s: Sel) -> Pair {
            value_as(me)
        }

        - "rectValue" "{CGRect={CGPoint=dd}{CGSize=dd}}@:"
        fn(me: Id, s: Sel) -> Quad {
            value_as(me)
        }

        - "edgeInsetsValue" "{NSEdgeInsets=dddd}@:"
        fn(me: Id, s: Sel) -> Quad {
            value_as(me)
        }

        - "isEqualToValue:" "c@:@"
        fn(me: Id, s: Sel, o: Id) -> bool {
            equal(me, o)
        }

        - "copyWithZone:" "@@:^v"
        fn(me: Id, s: Sel, z: usize) -> Id {
            objc_retain(me)
        }
    }

    class __NSConcreteValue: NSValue [ValVars] {
        - "objCType" "r*@:"
        fn(me: Id, s: Sel) -> usize {
            (*ivars::<ValVars>(me).0.get()).1.as_ptr() as usize
        }

        - "getValue:" "v@:^v"
        fn(me: Id, s: Sel, p: *mut u8) {
            let v = &*ivars::<ValVars>(me).0.get();
            std::ptr::copy_nonoverlapping(v.0.as_ptr(), p, v.0.len());
        }

        - "isEqual:" "c@:@"
        fn(me: Id, s: Sel, o: Id) -> bool {
            me == o
                || try_ivars::<ValVars>(o).is_some_and(|v| *v.0.get() == *ivars::<ValVars>(me).0.get())
        }

        - "hash" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            (*ivars::<ValVars>(me).0.get())
                .0
                .iter()
                .fold(5381, |h: usize, b| h.wrapping_mul(33) ^ *b as usize)
        }

        - "description" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let (bytes, data) = &*ivars::<ValVars>(me).0.get();
            let f = |i: usize| {
                show(
                    f64::from_le_bytes(bytes[i * 8..i * 8 + 8].try_into().unwrap()),
                    false,
                )
            };
            let q = |i: usize| u64::from_le_bytes(bytes[i * 8..i * 8 + 8].try_into().unwrap());
            string(&match &data[..data.len() - 1] {
                b"{CGPoint=dd}" => format!("NSPoint: {{{}, {}}}", f(0), f(1)),
                b"{CGSize=dd}" => format!("NSSize: {{{}, {}}}", f(0), f(1)),
                b"{CGRect={CGPoint=dd}{CGSize=dd}}" => {
                    format!("NSRect: {{{{{}, {}}}, {{{}, {}}}}}", f(0), f(1), f(2), f(3))
                }
                b"{_NSRange=QQ}" => format!("NSRange: {{{}, {}}}", q(0), q(1)),
                _ => format!(
                    "{{length = {}, bytes = 0x{}}}",
                    bytes.len(),
                    bytes.iter().map(|x| format!("{x:02x}")).collect::<String>()
                ),
            })
        }
    }

    class NSNumber: NSValue [()] {
        + "allocWithZone:" "@@:^v"
        fn(me: Id, s: Sel, z: usize) -> Id {
            create(if me == cls!("NSNumber") {
                cls!("__NSCFNumber")
            } else {
                me
            })
        }

        + "numberWithBool:" "@@:c"
        fn(me: Id, s: Sel, v: i8) -> Id {
            boolean(v != 0)
        }

        + "numberWithChar:" "@@:c"
        fn(me: Id, s: Sel, v: i8) -> Id {
            make_num(Num::I(v as i64), b'c')
        }

        + "numberWithUnsignedChar:" "@@:C"
        fn(me: Id, s: Sel, v: u8) -> Id {
            make_num(Num::I(v as i64), b's')
        }

        + "numberWithShort:" "@@:s"
        fn(me: Id, s: Sel, v: i16) -> Id {
            make_num(Num::I(v as i64), b's')
        }

        + "numberWithUnsignedShort:" "@@:S"
        fn(me: Id, s: Sel, v: u16) -> Id {
            make_num(Num::I(v as i64), b'i')
        }

        + "numberWithInt:" "@@:i"
        fn(me: Id, s: Sel, v: i32) -> Id {
            make_num(Num::I(v as i64), b'i')
        }

        + "numberWithUnsignedInt:" "@@:I"
        fn(me: Id, s: Sel, v: u32) -> Id {
            make_num(Num::I(v as i64), b'q')
        }

        + "numberWithLong:" "@@:q"
        fn(me: Id, s: Sel, v: i64) -> Id {
            integer(v)
        }

        + "numberWithUnsignedLong:" "@@:Q"
        fn(me: Id, s: Sel, v: u64) -> Id {
            unsigned(v)
        }

        + "numberWithLongLong:" "@@:q"
        fn(me: Id, s: Sel, v: i64) -> Id {
            integer(v)
        }

        + "numberWithUnsignedLongLong:" "@@:Q"
        fn(me: Id, s: Sel, v: u64) -> Id {
            unsigned(v)
        }

        + "numberWithInteger:" "@@:q"
        fn(me: Id, s: Sel, v: i64) -> Id {
            integer(v)
        }

        + "numberWithUnsignedInteger:" "@@:Q"
        fn(me: Id, s: Sel, v: u64) -> Id {
            unsigned(v)
        }

        + "numberWithFloat:" "@@:f"
        fn(me: Id, s: Sel, v: f32) -> Id {
            make_num(Num::D(v as f64), b'f')
        }

        + "numberWithDouble:" "@@:d"
        fn(me: Id, s: Sel, v: f64) -> Id {
            number(v)
        }

        + "supportsSecureCoding" "c@:"
        fn(me: Id, s: Sel) -> bool {
            true
        }

        - "initWithBool:" "@@:c"
        fn(me: Id, s: Sel, v: i8) -> Id {
            fill(me, Num::I((v != 0) as i64), b'B')
        }

        - "initWithChar:" "@@:c"
        fn(me: Id, s: Sel, v: i8) -> Id {
            fill(me, Num::I(v as i64), b'c')
        }

        - "initWithUnsignedChar:" "@@:C"
        fn(me: Id, s: Sel, v: u8) -> Id {
            fill(me, Num::I(v as i64), b's')
        }

        - "initWithShort:" "@@:s"
        fn(me: Id, s: Sel, v: i16) -> Id {
            fill(me, Num::I(v as i64), b's')
        }

        - "initWithUnsignedShort:" "@@:S"
        fn(me: Id, s: Sel, v: u16) -> Id {
            fill(me, Num::I(v as i64), b'i')
        }

        - "initWithInt:" "@@:i"
        fn(me: Id, s: Sel, v: i32) -> Id {
            fill(me, Num::I(v as i64), b'i')
        }

        - "initWithUnsignedInt:" "@@:I"
        fn(me: Id, s: Sel, v: u32) -> Id {
            fill(me, Num::I(v as i64), b'q')
        }

        - "initWithLong:" "@@:q"
        fn(me: Id, s: Sel, v: i64) -> Id {
            fill(me, Num::I(v), b'q')
        }

        - "initWithUnsignedLong:" "@@:Q"
        fn(me: Id, s: Sel, v: u64) -> Id {
            fill(me, Num::U(v), b'Q')
        }

        - "initWithLongLong:" "@@:q"
        fn(me: Id, s: Sel, v: i64) -> Id {
            fill(me, Num::I(v), b'q')
        }

        - "initWithUnsignedLongLong:" "@@:Q"
        fn(me: Id, s: Sel, v: u64) -> Id {
            fill(me, Num::U(v), b'Q')
        }

        - "initWithInteger:" "@@:q"
        fn(me: Id, s: Sel, v: i64) -> Id {
            fill(me, Num::I(v), b'q')
        }

        - "initWithUnsignedInteger:" "@@:Q"
        fn(me: Id, s: Sel, v: u64) -> Id {
            fill(me, Num::U(v), b'Q')
        }

        - "initWithFloat:" "@@:f"
        fn(me: Id, s: Sel, v: f32) -> Id {
            fill(me, Num::D(v as f64), b'f')
        }

        - "initWithDouble:" "@@:d"
        fn(me: Id, s: Sel, v: f64) -> Id {
            fill(me, Num::D(v), b'd')
        }

        - "boolValue" "c@:"
        fn(me: Id, s: Sel) -> bool {
            val(me).as_f64() != 0.0
        }

        - "charValue" "c@:"
        fn(me: Id, s: Sel) -> i32 {
            val(me).as_i64() as i32
        }

        - "unsignedCharValue" "C@:"
        fn(me: Id, s: Sel) -> u32 {
            val(me).as_u64() as u8 as u32
        }

        - "shortValue" "s@:"
        fn(me: Id, s: Sel) -> i32 {
            val(me).as_i64() as i16 as i32
        }

        - "unsignedShortValue" "S@:"
        fn(me: Id, s: Sel) -> u32 {
            val(me).as_u64() as u16 as u32
        }

        - "intValue" "i@:"
        fn(me: Id, s: Sel) -> i32 {
            val(me).as_i64() as i32
        }

        - "unsignedIntValue" "I@:"
        fn(me: Id, s: Sel) -> u32 {
            val(me).as_u64() as u32
        }

        - "longValue" "q@:"
        fn(me: Id, s: Sel) -> i64 {
            val(me).as_i64()
        }

        - "unsignedLongValue" "Q@:"
        fn(me: Id, s: Sel) -> u64 {
            val(me).as_u64()
        }

        - "longLongValue" "q@:"
        fn(me: Id, s: Sel) -> i64 {
            val(me).as_i64()
        }

        - "unsignedLongLongValue" "Q@:"
        fn(me: Id, s: Sel) -> u64 {
            val(me).as_u64()
        }

        - "integerValue" "q@:"
        fn(me: Id, s: Sel) -> i64 {
            val(me).as_i64()
        }

        - "unsignedIntegerValue" "Q@:"
        fn(me: Id, s: Sel) -> u64 {
            val(me).as_u64()
        }

        - "floatValue" "f@:"
        fn(me: Id, s: Sel) -> f32 {
            val(me).as_f64() as f32
        }

        - "doubleValue" "d@:"
        fn(me: Id, s: Sel) -> f64 {
            val(me).as_f64()
        }

        - "stringValue" "@@:"
        fn(me: Id, s: Sel) -> Id {
            string(&number_text(me))
        }

        - "description" "@@:"
        fn(me: Id, s: Sel) -> Id {
            string(&number_text(me))
        }

        - "descriptionWithLocale:" "@@:@"
        fn(me: Id, s: Sel, l: Id) -> Id {
            string(&number_text(me))
        }

        - "objCType" "r*@:"
        fn(me: Id, s: Sel) -> usize {
            match num(me).map_or(b'q', |n| n.1) {
                b'c' | b'B' => c"c",
                b's' => c"s",
                b'i' => c"i",
                b'Q' => c"Q",
                b'f' => c"f",
                b'd' => c"d",
                _ => c"q",
            }
            .as_ptr() as usize
        }

        - "getValue:" "v@:^v"
        fn(me: Id, s: Sel, p: usize) {
            let (number, t) = num(me).unwrap_or((Num::I(0), b'q'));
            match t {
                b'c' | b'B' => write_at(p, number.as_i64() as i8),
                b's' => write_at(p, number.as_i64() as i16),
                b'i' => write_at(p, number.as_i64() as i32),
                b'Q' => write_at(p, number.as_u64()),
                b'f' => write_at(p, number.as_f64() as f32),
                b'd' => write_at(p, number.as_f64()),
                _ => write_at(p, number.as_i64()),
            }
        }

        - "compare:" "q@:@"
        fn(me: Id, s: Sel, o: Id) -> isize {
            let Some(b) = num(o) else {
                raise(
                    "NSInvalidArgumentException",
                    "-[NSNumber compare:]: the other value is not a number",
                )
            };
            val(me).cmp(b.0) as isize
        }

        - "isEqualToNumber:" "c@:@"
        fn(me: Id, s: Sel, o: Id) -> bool {
            num(o).is_some_and(|b| val(me).cmp(b.0).is_eq())
        }

        - "isEqual:" "c@:@"
        fn(me: Id, s: Sel, o: Id) -> bool {
            me == o
                || num(o).is_some_and(|b| {
                    let a = val(me);
                    !(a.as_f64().is_nan() ^ b.0.as_f64().is_nan()) && a.cmp(b.0).is_eq()
                })
        }

        - "hash" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            hash_num(val(me))
        }

        - "classForCoder" "#@:"
        fn(me: Id, s: Sel) -> Class {
            cls!("NSNumber")
        }
    }

    class __NSCFNumber: NSNumber [NumVars] {}

    class NSConstantIntegerNumber: NSNumber [()] {
        - "retain" "@@:"
        fn(me: Id, s: Sel) -> Id {
            me
        }

        - "release" "v@:"
        fn(me: Id, s: Sel) {}

        - "autorelease" "@@:"
        fn(me: Id, s: Sel) -> Id {
            me
        }

        - "copyWithZone:" "@@:^v"
        fn(me: Id, s: Sel, z: usize) -> Id {
            me
        }
    }

    class NSConstantDoubleNumber: NSNumber [()] {
        - "retain" "@@:"
        fn(me: Id, s: Sel) -> Id {
            me
        }

        - "release" "v@:"
        fn(me: Id, s: Sel) {}

        - "autorelease" "@@:"
        fn(me: Id, s: Sel) -> Id {
            me
        }

        - "copyWithZone:" "@@:^v"
        fn(me: Id, s: Sel, z: usize) -> Id {
            me
        }
    }

    class NSConstantFloatNumber: NSNumber [()] {
        - "retain" "@@:"
        fn(me: Id, s: Sel) -> Id {
            me
        }

        - "release" "v@:"
        fn(me: Id, s: Sel) {}

        - "autorelease" "@@:"
        fn(me: Id, s: Sel) -> Id {
            me
        }

        - "copyWithZone:" "@@:^v"
        fn(me: Id, s: Sel, z: usize) -> Id {
            me
        }
    }

    class __NSCFBoolean: NSNumber [NumVars] {
        - "retain" "@@:"
        fn(me: Id, s: Sel) -> Id {
            me
        }

        - "release" "v@:"
        fn(me: Id, s: Sel) {}

        - "autorelease" "@@:"
        fn(me: Id, s: Sel) -> Id {
            me
        }
    }
}

crate::apis_c! {
    fn CFBooleanGetValue(o: Id) -> bool {
        num(o).is_some_and(|n| n.0.as_i64() != 0)
    }

    fn CFNumberCreate(a: Id, t: isize, p: usize) -> Id {
        read_cf(t, p).map_or(0, |(n, t)| objc_retain(make_num(n, t)))
    }

    fn CFNumberGetType(o: Id) -> isize {
        match num(o).map(|n| n.1) {
            Some(b'c' | b'B') => 1,
            Some(b's') => 2,
            Some(b'i') => 3,
            Some(b'f') => 5,
            Some(b'd') => 6,
            Some(_) => 4,
            None => 0,
        }
    }

    fn CFNumberGetByteSize(o: Id) -> isize {
        match num(o).map(|n| n.1) {
            Some(b'c' | b'B') => 1,
            Some(b's') => 2,
            Some(b'i' | b'f') => 4,
            _ => 8,
        }
    }

    fn CFNumberIsFloatType(o: Id) -> bool {
        matches!(num(o), Some((Num::D(_), _)))
    }

    fn CFNumberGetValue(o: Id, t: isize, p: usize) -> bool {
        let Some((number, _)) = num(o) else { return false };
        let (i, f) = (number.as_i64(), number.as_f64());
        let whole = f == f.trunc();
        match t {
            1 | 7 => {
                write_at(p, i as i8);
                whole && i as i8 as i64 == i
            }
            2 | 8 => {
                write_at(p, i as i16);
                whole && i as i16 as i64 == i
            }
            3 | 9 => {
                write_at(p, i as i32);
                whole && i as i32 as i64 == i
            }
            4 | 10 | 11 | 14 | 15 => {
                write_at(p, i);
                whole
            }
            5 | 12 => {
                write_at(p, f as f32);
                f as f32 as f64 == f || f.is_nan()
            }
            6 | 13 | 16 => {
                write_at(p, f);
                true
            }
            _ => false,
        }
    }

    fn CFNumberCompare(a: Id, b: Id, c: usize) -> isize {
        msg!(a, "compare:", (Id) -> isize, b)
    }
}

pub fn constants(map: &mut HashMap<&'static str, usize>) {
    for (name, object) in [
        ("__kCFBooleanTrue", boolean(true)),
        ("__kCFBooleanFalse", boolean(false)),
        ("__NSArray0__struct", array(&[])),
        ("__NSDictionary0__struct", dict(&[])),
    ] {
        map.insert(name, unsafe { objc_retain(object) });
    }
    map.insert("kCFBooleanTrue", cell(boolean(true)));
    map.insert("kCFBooleanFalse", cell(boolean(false)));
    map.insert("kCFNumberNaN", cell(objc_kept(number(f64::NAN))));
    map.insert(
        "kCFNumberPositiveInfinity",
        cell(objc_kept(number(f64::INFINITY))),
    );
    map.insert(
        "kCFNumberNegativeInfinity",
        cell(objc_kept(number(f64::NEG_INFINITY))),
    );
}

pub fn objc_kept(o: Id) -> Id {
    unsafe { objc_retain(o) }
}
