use std::collections::HashMap;

use super::errors::{throw_overflow_error, throw_system_error};
use super::text::{put, Letter, Str};
use crate::sys;
use crate::util::*;

unsafe fn part<'a, T>(a: *mut T, e: *mut T) -> &'a mut [T] {
    if a == e {
        &mut []
    } else {
        std::slice::from_raw_parts_mut(a, (e as usize - a as usize) / size_of::<T>())
    }
}

unsafe extern "C" fn sort<T: Ord>(a: *mut T, e: *mut T, _less: usize) {
    part(a, e).sort_unstable()
}

unsafe extern "C" fn sort_f32(a: *mut f32, e: *mut f32, _less: usize) {
    part(a, e).sort_unstable_by(f32::total_cmp)
}

unsafe extern "C" fn sort_f64(a: *mut f64, e: *mut f64, _less: usize) {
    part(a, e).sort_unstable_by(f64::total_cmp)
}

pub fn constants(map: &mut HashMap<&'static str, usize>) {
    macro_rules! sorts {
        ($($c:literal $t:ty),*) => {
            $(
                map.insert(
                    concat!("_ZNSt3__16__sortIRNS_6__lessI", $c, $c, "EEP", $c, "EEvT0_S5_T_"),
                    sort::<$t> as *const () as usize
                );
            )*
        };
    }
    sorts!(
        "c" i8, "w" i32, "a" i8, "h" u8, "s" i16, "t" u16, "i" i32, "j" u32, "l" i64, "m" u64, "x" i64,
        "y" u64
    );
    map.insert(
        "_ZNSt3__16__sortIRNS_6__lessIffEEPfEEvT0_S5_T_",
        sort_f32 as *const () as usize,
    );
    map.insert(
        "_ZNSt3__16__sortIRNS_6__lessIddEEPdEEvT0_S5_T_",
        sort_f64 as *const () as usize,
    );

    static EMPTY: [u8; 16] = [0; 16];
    for (i, name) in [
        "_ZSt7nothrow",
        "_ZNSt3__112placeholders2_1E",
        "_ZNSt3__112placeholders2_2E",
        "_ZNSt3__112placeholders2_3E",
        "_ZNSt3__112placeholders2_4E",
        "_ZNSt3__112placeholders2_5E",
        "_ZNSt3__112placeholders2_6E",
        "_ZNSt3__112placeholders2_7E",
        "_ZNSt3__112placeholders2_8E",
        "_ZNSt3__112placeholders2_9E",
        "_ZNSt3__112placeholders3_10E",
        "_ZNSt3__119piecewise_constructE",
        "_ZNSt3__18in_placeE",
    ]
    .into_iter()
    .enumerate()
    {
        map.insert(name, &EMPTY[i] as *const u8 as usize);
    }
}

fn power(mut b: u64, mut e: u64, m: u64) -> u64 {
    let mut r = 1;
    b %= m;
    while e > 0 {
        if e & 1 != 0 {
            r = (r as u128 * b as u128 % m as u128) as u64;
        }
        b = (b as u128 * b as u128 % m as u128) as u64;
        e >>= 1;
    }
    r
}

fn is_prime(count: u64) -> bool {
    const P: [u64; 12] = [2, 3, 5, 7, 11, 13, 17, 19, 23, 29, 31, 37];
    for p in P {
        if count % p == 0 {
            return count == p;
        }
    }
    if count < 41 * 41 {
        return count > 1;
    }
    if count < 200_000 {
        return (41..)
            .step_by(2)
            .take_while(|d| d * d <= count)
            .all(|d| count % d != 0);
    }
    let s = (count - 1).trailing_zeros();
    let few: &[u64] = if count < 3_215_031_751 { &P[..4] } else { &P };
    few.iter().all(|a| {
        let mut x = power(*a, (count - 1) >> s, count);
        if x == 1 || x == count - 1 {
            return true;
        }
        for _ in 1..s {
            x = (x as u128 * x as u128 % count as u128) as u64;
            if x == count - 1 {
                return true;
            }
        }
        false
    })
}

const SPACE: u32 = 0x4000;
const WORD: u32 = 0x80;
const ALPHA: u32 = 0x100;
const DIGIT: u32 = 0x400;

const NAMES: [&str; 128] = [
    "NUL",
    "SOH",
    "STX",
    "ETX",
    "EOT",
    "ENQ",
    "ACK",
    "alert",
    "backspace",
    "tab",
    "newline",
    "vertical-tab",
    "form-feed",
    "carriage-return",
    "SO",
    "SI",
    "DLE",
    "DC1",
    "DC2",
    "DC3",
    "DC4",
    "NAK",
    "SYN",
    "ETB",
    "CAN",
    "EM",
    "SUB",
    "ESC",
    "IS4",
    "IS3",
    "IS2",
    "IS1",
    "space",
    "exclamation-mark",
    "quotation-mark",
    "number-sign",
    "dollar-sign",
    "percent-sign",
    "ampersand",
    "apostrophe",
    "left-parenthesis",
    "right-parenthesis",
    "asterisk",
    "plus-sign",
    "comma",
    "hyphen-minus",
    "period",
    "slash",
    "zero",
    "one",
    "two",
    "three",
    "four",
    "five",
    "six",
    "seven",
    "eight",
    "nine",
    "colon",
    "semicolon",
    "less-than-sign",
    "equals-sign",
    "greater-than-sign",
    "question-mark",
    "commercial-at",
    "A",
    "B",
    "C",
    "D",
    "E",
    "F",
    "G",
    "H",
    "I",
    "J",
    "K",
    "L",
    "M",
    "N",
    "O",
    "P",
    "Q",
    "R",
    "S",
    "T",
    "U",
    "V",
    "W",
    "X",
    "Y",
    "Z",
    "left-square-bracket",
    "backslash",
    "right-square-bracket",
    "circumflex",
    "underscore",
    "grave-accent",
    "a",
    "b",
    "c",
    "d",
    "e",
    "f",
    "g",
    "h",
    "i",
    "j",
    "k",
    "l",
    "m",
    "n",
    "o",
    "p",
    "q",
    "r",
    "s",
    "t",
    "u",
    "v",
    "w",
    "x",
    "y",
    "z",
    "left-brace",
    "vertical-line",
    "right-brace",
    "tilde",
    "DEL",
];

const ALSO: [(&str, u8); 9] = [
    ("hyphen", b'-'),
    ("full-stop", b'.'),
    ("solidus", b'/'),
    ("reverse-solidus", b'\\'),
    ("circumflex-accent", b'^'),
    ("low-line", b'_'),
    ("left-curly-bracket", b'{'),
    ("right-curly-bracket", b'}'),
    ("backslash", b'\\'),
];

unsafe fn any<T: Letter>(node: usize, s: usize) {
    let (at, end): (*const T, *const T) = (read_at(s + 16), read_at(s + 24));
    if at != end
        && !matches!((*at).code(), 10 | 13)
        && !(T::WIDE && matches!((*at).code(), 0x2028 | 0x2029))
    {
        write_at(s, -995i32);
        write_at(s + 16, at.add(1));
        write_at(s + 80, read_at::<usize>(node + 8));
    } else {
        write_at(s, -993i32);
        write_at(s + 80, 0usize);
    }
}

symbols! { list;
    "_ZNSt3__112__next_primeEm"
    fn next_prime(n: usize) -> usize {
        let mut number = n as u64;
        if number < 3 {
            return if number == 0 { 0 } else { 2 };
        }
        if number > 0xffff_ffff_ffff_ffc5 {
            throw_overflow_error("__next_prime overflow")
        }
        number |= 1;
        while !is_prime(number) {
            number += 2;
        }
        number as usize
    }

    "_ZNSt3__113random_deviceC1ERKNS_12basic_stringIcNS_11char_traitsIcEENS_9allocatorIcEEEE"
    | "_ZNSt3__113random_deviceC2ERKNS_12basic_stringIcNS_11char_traitsIcEENS_9allocatorIcEEEE"
    fn random_new(_r: usize, name: *const Str<u8>) {
        if (*name).slice() != b"/dev/urandom" {
            let s = String::from_utf8_lossy((*name).slice()).into_owned();
            throw_system_error(2, &format!("random device not supported {s}"))
        }
    }

    "_ZNSt3__113random_deviceD1Ev" | "_ZNSt3__113random_deviceD2Ev"
    fn random_end(_r: usize) {}

    "_ZNSt3__113random_deviceclEv"
    fn random(_r: usize) -> u32 {
        let mut v = 0u32;
        while sys::getrandom(&mut v as *mut u32 as *mut _, 4, 0) != 4 {}
        v
    }

    "_ZNKSt3__113random_device7entropyEv"
    fn entropy(_r: usize) -> f64 {
        0.0
    }

    "_ZNSt3__115__get_classnameEPKcb"
    fn class_name(n: *const u8, any_case: bool) -> u32 {
        let mask = match astr(n).as_str() {
            "alnum" => ALPHA | DIGIT,
            "alpha" => ALPHA,
            "blank" => 0x20000,
            "cntrl" => 0x200,
            "d" | "digit" => DIGIT,
            "graph" => ALPHA | DIGIT | 0x2000,
            "lower" => 0x1000,
            "print" => 0x40000,
            "punct" => 0x2000,
            "s" | "space" => SPACE,
            "upper" => 0x8000,
            "w" => ALPHA | DIGIT | WORD,
            "xdigit" => 0x10000,
            _ => 0,
        };
        if any_case && mask & 0x9000 != 0 {
            mask | ALPHA
        } else {
            mask
        }
    }

    "_ZNSt3__120__get_collation_nameEPKc"
    fn collation_name(result: *mut Str<u8>, n: *const u8) -> *mut Str<u8> {
        let text = astr(n);
        let names = NAMES
            .iter()
            .position(|x| *x == text)
            .map(|i| i as u8)
            .or_else(|| ALSO.iter().find(|x| x.0 == text).map(|x| x.1));
        match names {
            Some(letter) => {
                *result = Str::EMPTY;
                (*result).push(letter);
                result
            }
            None => put(result, if text.len() == 1 { &text } else { "" }),
        }
    }

    "_ZNKSt3__123__match_any_but_newlineIcE6__execERNS_7__stateIcEE"
    fn any_c(node: usize, s: usize) {
        any::<u8>(node, s)
    }

    "_ZNKSt3__123__match_any_but_newlineIwE6__execERNS_7__stateIwEE"
    fn any_w(node: usize, s: usize) {
        any::<i32>(node, s)
    }

    "_ZNSt3__15alignEmmRPvRm"
    fn align(a: usize, n: usize, p: *mut usize, room: *mut usize) -> usize {
        let q = (*p + a - 1) & !(a - 1);
        let d = q - *p;
        if n > *room || d > *room - n {
            return 0;
        }
        *p = q;
        *room -= d;
        q
    }

    "_ZNSt3__122__libcpp_verbose_abortEPKcz"
    fn verbose_abort(f: *const u8) -> ! {
        eprintln!("libc++: {}", astr(f).trim_end());
        std::process::abort()
    }
}
