use std::collections::HashMap;
use std::ffi::CStr;
use std::sync::atomic::AtomicI32;
use std::sync::atomic::Ordering::*;

use super::except::throw_new;
use super::text::{self, Str};
use super::types::{class, first, single, Class, Single};
use super::{delete, virt, Pointer, Shared};
use crate::sys;
use crate::util::*;

unsafe fn text_new(p: *const u8, count: usize) -> usize {
    let r = sys::malloc(count + 25) as usize;
    if r == 0 {
        throw_bad_alloc()
    }
    write_at(r, [count, count]);
    write_at(r + 16, 1i32);
    std::ptr::copy_nonoverlapping(p, (r + 24) as *mut u8, count);
    write_at(r + 24 + count, 0u8);
    r + 24
}

unsafe fn text_share(t: usize) -> usize {
    (*((t - 8) as *const AtomicI32)).fetch_add(1, Relaxed);
    t
}

unsafe fn text_drop(t: usize) {
    if t != 0 && (*((t - 8) as *const AtomicI32)).fetch_sub(1, AcqRel) == 1 {
        sys::free((t - 24) as *mut _);
    }
}

unsafe fn make(e: usize, vt: Pointer, p: *const u8, n: usize) {
    write_at(e, vt);
    write_at(e + 8, text_new(p, n));
}

unsafe extern "C" fn plain_end(_e: usize) {}

unsafe extern "C" fn plain_delete(e: usize) {
    delete(e)
}

pub unsafe extern "C" fn text_end(e: usize) {
    text_drop(read_at(e + 8));
}

unsafe extern "C" fn text_delete(e: usize) {
    text_end(e);
    delete(e)
}

unsafe extern "C" fn text_what(e: usize) -> usize {
    read_at(e + 8)
}

type VTable = Shared<[Pointer; 5]>;

macro_rules! errors {
    ($($ti:ident $vt:ident $t:literal $f:literal $base:expr, $e:ident $d:ident $w:tt;)*) => {
        $(
            pub static $ti: Single = single(errors!(@c $t), &raw const $base as Pointer);
            pub static $vt: VTable = Shared([
                std::ptr::null(),
                &raw const $ti as Pointer,
                $e as Pointer,
                $d as Pointer,
                {
                    errors!(@w $w);
                    what as Pointer
                }
            ]);
        )*

        fn all(v: &mut HashMap<&'static str, usize>) {
            $({
                errors!(@w $w);

                unsafe extern "C" fn new(e: usize) {
                    write_at(e, first(&$vt));
                }
                for (n, a) in [
                    (concat!("_ZTI", $t), &raw const $ti as usize),
                    (concat!("_ZTS", $t), $ti.0[1] as usize),
                    (concat!("_ZTV", $t), &raw const $vt as usize),
                    (concat!("_ZN", $f, "D0Ev"), $d as *const () as usize),
                    (concat!("_ZN", $f, "D1Ev"), $e as *const () as usize),
                    (concat!("_ZN", $f, "D2Ev"), $e as *const () as usize),
                    (concat!("_ZNK", $f, "4whatEv"), what as *const () as usize),
                    (concat!("_ZN", $f, "C1Ev"), new as *const () as usize),
                    (concat!("_ZN", $f, "C2Ev"), new as *const () as usize)
                ] {
                    v.insert(n, a);
                }
            })*
        }
    };
    (@c $t:literal) => {
        match CStr::from_bytes_with_nul(concat!($t, "\0").as_bytes()) {
            Ok(s) => s,
            Err(_) => panic!()
        }
    };
    (@w text) => {
        use text_what as what;
    };
    (@w $s:literal) => {
        unsafe extern "C" fn what(_e: usize) -> usize { concat!($s, "\0").as_ptr() as usize }
    };
}

pub static TI_EXCEPTION: Class = class(c"St9exception");

unsafe extern "C" fn exception_what(_e: usize) -> usize {
    c"std::exception".as_ptr() as usize
}

pub static VT_EXCEPTION: VTable = Shared([
    std::ptr::null(),
    &raw const TI_EXCEPTION as Pointer,
    plain_end as Pointer,
    plain_delete as Pointer,
    exception_what as Pointer,
]);
errors! {
    TI_BAD_EXCEPTION VT_BAD_EXCEPTION "St13bad_exception" "St13bad_exception" TI_EXCEPTION, plain_end plain_delete "std::bad_exception";
    TI_BAD_ALLOC VT_BAD_ALLOC "St9bad_alloc" "St9bad_alloc" TI_EXCEPTION, plain_end plain_delete "std::bad_alloc";
    TI_BAD_LENGTH VT_BAD_LENGTH "St20bad_array_new_length" "St20bad_array_new_length" TI_BAD_ALLOC, plain_end plain_delete "bad_array_new_length";
    TI_BAD_CAST VT_BAD_CAST "St8bad_cast" "St8bad_cast" TI_EXCEPTION, plain_end plain_delete "std::bad_cast";
    TI_BAD_TYPEID VT_BAD_TYPEID "St10bad_typeid" "St10bad_typeid" TI_EXCEPTION, plain_end plain_delete "std::bad_typeid";
    TI_BAD_OPTIONAL VT_BAD_OPTIONAL "St19bad_optional_access" "St19bad_optional_access" TI_EXCEPTION, plain_end plain_delete "bad_optional_access";
    TI_BAD_VARIANT VT_BAD_VARIANT "St18bad_variant_access" "St18bad_variant_access" TI_EXCEPTION, plain_end plain_delete "bad_variant_access";
    TI_BAD_ANY VT_BAD_ANY "St12bad_any_cast" "St12bad_any_cast" TI_BAD_CAST, plain_end plain_delete "bad any cast";
    TI_BAD_WEAK VT_BAD_WEAK "NSt3__112bad_weak_ptrE" "St3__112bad_weak_ptr" TI_EXCEPTION, plain_end plain_delete "bad_weak_ptr";
    TI_BAD_CALL VT_BAD_CALL "NSt3__117bad_function_callE" "St3__117bad_function_call" TI_EXCEPTION, plain_end plain_delete "std::bad_function_call";
    TI_LOGIC VT_LOGIC "St11logic_error" "St11logic_error" TI_EXCEPTION, text_end text_delete text;
    TI_DOMAIN VT_DOMAIN "St12domain_error" "St12domain_error" TI_LOGIC, text_end text_delete text;
    TI_ARGUMENT VT_ARGUMENT "St16invalid_argument" "St16invalid_argument" TI_LOGIC, text_end text_delete text;
    TI_LENGTH VT_LENGTH "St12length_error" "St12length_error" TI_LOGIC, text_end text_delete text;
    TI_RANGE_OUT VT_RANGE_OUT "St12out_of_range" "St12out_of_range" TI_LOGIC, text_end text_delete text;
    TI_FUTURE VT_FUTURE "NSt3__112future_errorE" "St3__112future_error" TI_LOGIC, text_end text_delete text;
    TI_RUNTIME VT_RUNTIME "St13runtime_error" "St13runtime_error" TI_EXCEPTION, text_end text_delete text;
    TI_RANGE VT_RANGE "St11range_error" "St11range_error" TI_RUNTIME, text_end text_delete text;
    TI_OVERFLOW VT_OVERFLOW "St14overflow_error" "St14overflow_error" TI_RUNTIME, text_end text_delete text;
    TI_UNDERFLOW VT_UNDERFLOW "St15underflow_error" "St15underflow_error" TI_RUNTIME, text_end text_delete text;
    TI_REGEX VT_REGEX "NSt3__111regex_errorE" "St3__111regex_error" TI_RUNTIME, text_end text_delete text;
    TI_SYSTEM VT_SYSTEM "NSt3__112system_errorE" "St3__112system_error" TI_RUNTIME, text_end text_delete text;
    TI_IOS VT_IOS "NSt3__18ios_base7failureE" "St3__18ios_base7failure" TI_SYSTEM, text_end text_delete text;
}

#[cold]
unsafe fn throw_text(ti: &'static Single, vtable: &'static VTable, text: &str) -> ! {
    throw_new(16, ti as *const Single as Pointer, text_end, |e| {
        make(e, first(vtable), text.as_ptr(), text.len())
    })
}

#[cold]
pub unsafe fn throw_bad_alloc() -> ! {
    throw_new(8, &raw const TI_BAD_ALLOC as Pointer, plain_end, |e| {
        write_at(e, first(&VT_BAD_ALLOC))
    })
}

#[cold]
pub unsafe fn throw_bad_cast() -> ! {
    throw_new(8, &raw const TI_BAD_CAST as Pointer, plain_end, |e| {
        write_at(e, first(&VT_BAD_CAST))
    })
}

#[cold]
pub unsafe fn throw_out_of_range(s: &str) -> ! {
    throw_text(&TI_RANGE_OUT, &VT_RANGE_OUT, s)
}

#[cold]
pub unsafe fn throw_length_error(s: &str) -> ! {
    throw_text(&TI_LENGTH, &VT_LENGTH, s)
}

#[cold]
pub unsafe fn throw_invalid_argument(s: &str) -> ! {
    throw_text(&TI_ARGUMENT, &VT_ARGUMENT, s)
}

#[cold]
pub unsafe fn throw_overflow_error(s: &str) -> ! {
    throw_text(&TI_OVERFLOW, &VT_OVERFLOW, s)
}

#[cold]
pub unsafe fn throw_runtime_error(s: &str) -> ! {
    throw_text(&TI_RUNTIME, &VT_RUNTIME, s)
}

#[cold]
pub unsafe fn throw_system_error(code: i32, text: &str) -> ! {
    throw_new(32, &raw const TI_SYSTEM as Pointer, text_end, |e| {
        system_error(
            e,
            Code {
                val: code,
                cat: system_category(),
            },
            text,
            first(&VT_SYSTEM),
        )
    })
}

#[cold]
pub unsafe fn throw_ios_failure(text: &str) -> ! {
    throw_new(32, &raw const TI_IOS as Pointer, text_end, |e| {
        system_error(
            e,
            Code {
                val: 1,
                cat: iostream_category(),
            },
            text,
            first(&VT_IOS),
        )
    })
}

#[cold]
pub unsafe fn throw_future(code: i32) -> ! {
    throw_new(32, &raw const TI_FUTURE as Pointer, text_end, |e| {
        future_error(
            e,
            Code {
                val: code,
                cat: future_category(),
            },
        )
    })
}

pub const fn system_type() -> Pointer {
    &raw const TI_SYSTEM as Pointer
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Code {
    pub val: i32,
    pub cat: usize,
}

pub unsafe fn system_error(e: usize, code: Code, text: &str, pointer: Pointer) {
    let mut t = text.to_string();
    if code.val != 0 {
        if !t.is_empty() {
            t.push_str(": ");
        }
        t.push_str(&message(code));
    }
    make(e, pointer, t.as_ptr(), t.len());
    write_at(e + 16, code);
}

unsafe fn message(code: Code) -> String {
    let mut empty = Str::<u8>::EMPTY;
    virt!(code.cat, 6, (i32) -> (); to &mut empty, code.val);
    let t = String::from_utf8_lossy(empty.slice()).into_owned();
    text::end(&mut empty);
    t
}

type Cat = Shared<[Pointer; 1]>;
type CatVt = Shared<[Pointer; 9]>;

static TI_CATEGORY: Class = class(c"NSt3__114error_categoryE");
static TI_DO: Single = single(c"NSt3__112__do_messageE", &raw const TI_CATEGORY as Pointer);
static TI_GENERIC: Single = single(
    c"NSt3__124__generic_error_categoryE",
    &raw const TI_DO as Pointer,
);
static TI_SYSCAT: Single = single(
    c"NSt3__123__system_error_categoryE",
    &raw const TI_DO as Pointer,
);
static TI_IOSCAT: Single = single(
    c"NSt3__119__iostream_categoryE",
    &raw const TI_DO as Pointer,
);
static TI_FUTCAT: Single = single(
    c"NSt3__123__future_error_categoryE",
    &raw const TI_DO as Pointer,
);

const fn cat(pointer: Pointer, name: Pointer, condition: Pointer, message: Pointer) -> CatVt {
    Shared([
        std::ptr::null(),
        pointer,
        plain_end as Pointer,
        plain_delete as Pointer,
        name,
        condition,
        equal_condition as Pointer,
        equal_code as Pointer,
        message,
    ])
}

static VT_CATEGORY: CatVt = cat(
    &raw const TI_CATEGORY as Pointer,
    super::except::pure_virtual as Pointer,
    default_condition as Pointer,
    super::except::pure_virtual as Pointer,
);

static VT_GENERIC: CatVt = cat(
    &raw const TI_GENERIC as Pointer,
    generic_name as Pointer,
    default_condition as Pointer,
    errno_message as Pointer,
);

static VT_SYSCAT: CatVt = cat(
    &raw const TI_SYSCAT as Pointer,
    system_name as Pointer,
    system_condition as Pointer,
    errno_message as Pointer,
);

static VT_IOSCAT: CatVt = cat(
    &raw const TI_IOSCAT as Pointer,
    ios_name as Pointer,
    default_condition as Pointer,
    ios_message as Pointer,
);

static VT_FUTCAT: CatVt = cat(
    &raw const TI_FUTCAT as Pointer,
    future_name as Pointer,
    default_condition as Pointer,
    future_message as Pointer,
);

static GENERIC: Cat = Shared([first(&VT_GENERIC)]);
static SYSTEM: Cat = Shared([first(&VT_SYSCAT)]);
static IOSTREAM: Cat = Shared([first(&VT_IOSCAT)]);
static FUTURE: Cat = Shared([first(&VT_FUTCAT)]);

unsafe extern "C" fn generic_name(_c: usize) -> Pointer {
    c"generic".as_ptr() as Pointer
}

unsafe extern "C" fn system_name(_c: usize) -> Pointer {
    c"system".as_ptr() as Pointer
}

unsafe extern "C" fn ios_name(_c: usize) -> Pointer {
    c"iostream".as_ptr() as Pointer
}

unsafe extern "C" fn future_name(_c: usize) -> Pointer {
    c"future".as_ptr() as Pointer
}

const LAST: i32 = 106;

unsafe extern "C" fn system_condition(c: usize, e: i32) -> Code {
    if e > LAST {
        Code { val: e, cat: c }
    } else {
        Code {
            val: e,
            cat: generic_category(),
        }
    }
}

pub unsafe extern "C" fn errno_message(string: *mut Str<u8>, c: usize, e: i32) -> *mut Str<u8> {
    if e > LAST {
        return text::put(
            string,
            if c == generic_category() {
                "unspecified generic_category error"
            } else {
                "unspecified system_category error"
            },
        );
    }
    let mut b = [0u8; 256];
    crate::mac::system::strerror_r(e, b.as_mut_ptr(), 256);
    let text = astr(b.as_ptr());
    if text.is_empty() || text.starts_with("Unknown error") {
        return text::put(string, &format!("Unknown error: {e}"));
    }
    text::put(string, &text)
}

unsafe extern "C" fn ios_message(string: *mut Str<u8>, c: usize, e: i32) -> *mut Str<u8> {
    if e == 1 {
        text::put(string, "unspecified iostream_category error")
    } else {
        errno_message(string, c, e)
    }
}

unsafe extern "C" fn future_message(string: *mut Str<u8>, _c: usize, e: i32) -> *mut Str<u8> {
    text::put(
        string,
        match e {
            1 => "The future has already been retrieved from the promise or packaged_task.",
            2 => "The state of the promise has already been set.",
            3 => "Operation not permitted on an object without an associated state.",
            4 => {
                "The associated promise has been destructed prior to the associated state \
                 becoming ready."
            }
            _ => "unspecified future_errc value\n",
        },
    )
}

pub fn constants(map: &mut HashMap<&'static str, usize>) {
    all(map);
    for (name, a) in [
        ("_ZTISt9exception", &raw const TI_EXCEPTION as usize),
        ("_ZTSSt9exception", TI_EXCEPTION.0[1] as usize),
        ("_ZTVSt9exception", &raw const VT_EXCEPTION as usize),
        ("_ZNSt9exceptionD0Ev", plain_delete as *const () as usize),
        ("_ZNSt9exceptionD1Ev", plain_end as *const () as usize),
        ("_ZNSt9exceptionD2Ev", plain_end as *const () as usize),
        (
            "_ZNKSt9exception4whatEv",
            exception_what as *const () as usize,
        ),
        (
            "_ZTINSt3__114error_categoryE",
            &raw const TI_CATEGORY as usize,
        ),
        (
            "_ZTVNSt3__114error_categoryE",
            &raw const VT_CATEGORY as usize,
        ),
        (
            "_ZNSt3__114error_categoryD2Ev",
            plain_end as *const () as usize,
        ),
    ] {
        map.insert(name, a);
    }
}

unsafe fn with_length(p: *const u8) -> (*const u8, usize) {
    (p, slen(p))
}

unsafe fn utf(p: *const u8) -> String {
    astr(p)
}

symbols! { list;
    "__cxa_bad_cast" | "_ZSt16__throw_bad_castv"
    fn bad_cast() -> ! {
        throw_bad_cast()
    }

    "__cxa_bad_typeid"
    fn bad_typeid() -> ! {
        throw_new(8, &raw const TI_BAD_TYPEID as Pointer, plain_end, |e| {
            write_at(e, first(&VT_BAD_TYPEID))
        })
    }

    "__cxa_throw_bad_array_new_length" | "__cxa_throw_bad_array_length"
    fn bad_length() -> ! {
        throw_new(8, &raw const TI_BAD_LENGTH as Pointer, plain_end, |e| {
            write_at(e, first(&VT_BAD_LENGTH))
        })
    }

    "_ZSt17__throw_bad_allocv" | "_ZNSt3__117__throw_bad_allocEv"
    fn bad_alloc() -> ! {
        throw_bad_alloc()
    }

    "_ZNSt11logic_errorC1EPKc" | "_ZNSt11logic_errorC2EPKc"
    fn logic_c(e: usize, s: *const u8) {
        let (p, n) = with_length(s);
        make(e, first(&VT_LOGIC), p, n)
    }

    "_ZNSt11logic_errorC1ERKNSt3__112basic_stringIcNS0_11char_traitsIcEENS0_9allocatorIcEEEE"
    | "_ZNSt11logic_errorC2ERKNSt3__112basic_stringIcNS0_11char_traitsIcEENS0_9allocatorIcEEEE"
    fn logic_s(e: usize, s: *const Str<u8>) {
        make(e, first(&VT_LOGIC), (*s).data(), (*s).len())
    }

    "_ZNSt11logic_errorC1ERKS_" | "_ZNSt11logic_errorC2ERKS_"
    fn logic_copy(e: usize, o: usize) {
        write_at(e, first(&VT_LOGIC));
        write_at(e + 8, text_share(read_at(o + 8)));
    }

    "_ZNSt13runtime_errorC1EPKc" | "_ZNSt13runtime_errorC2EPKc"
    fn runtime_c(e: usize, s: *const u8) {
        let (p, n) = with_length(s);
        make(e, first(&VT_RUNTIME), p, n)
    }

    "_ZNSt13runtime_errorC1ERKNSt3__112basic_stringIcNS0_11char_traitsIcEENS0_9allocatorIcEEEE"
    | "_ZNSt13runtime_errorC2ERKNSt3__112basic_stringIcNS0_11char_traitsIcEENS0_9allocatorIcEEEE"
    fn runtime_s(e: usize, s: *const Str<u8>) {
        make(e, first(&VT_RUNTIME), (*s).data(), (*s).len())
    }

    "_ZNSt13runtime_errorC1ERKS_" | "_ZNSt13runtime_errorC2ERKS_"
    fn runtime_copy(e: usize, o: usize) {
        write_at(e, first(&VT_RUNTIME));
        write_at(e + 8, text_share(read_at(o + 8)));
    }

    "_ZNSt11logic_erroraSERKS_" | "_ZNSt13runtime_erroraSERKS_"
    fn text_set(e: usize, o: usize) -> usize {
        let new = text_share(read_at(o + 8));
        text_drop(read_at(e + 8));
        write_at(e + 8, new);
        e
    }

    "_ZNSt3__111regex_errorC1ENS_15regex_constants10error_typeE"
    | "_ZNSt3__111regex_errorC2ENS_15regex_constants10error_typeE"
    fn regex_error(e: usize, code: i32) {
        const T: [&str; 18] = [
            "Unknown error type",
            "The expression contained an invalid collating element name.",
            "The expression contained an invalid character class name.",
            "The expression contained an invalid escaped character, or a trailing escape.",
            "The expression contained an invalid back reference.",
            "The expression contained mismatched [ and ].",
            "The expression contained mismatched ( and ).",
            "The expression contained mismatched { and }.",
            "The expression contained an invalid range in a {} expression.",
            "The expression contained an invalid character range, such as [b-a] in most encodings.",
            "There was insufficient memory to convert the expression into a finite state machine.",
            "One of *?+{ was not preceded by a valid regular expression.",
            "The complexity of an attempted match against a regular expression exceeded a pre-set \
             level.",
            "There was insufficient memory to determine whether the regular expression could \
             match the specified character sequence.",
            "An invalid regex grammar has been requested.",
            "An empty regex is not allowed in the POSIX grammar.",
            "Unknown error type",
            "The parser did not consume the entire regular expression.",
        ];
        let s = T.get(code as usize).unwrap_or(&T[0]);
        make(e, first(&VT_REGEX), s.as_ptr(), s.len());
        write_at(e + 16, code);
    }

    "_ZNSt3__112system_errorC1ENS_10error_codeEPKc"
    | "_ZNSt3__112system_errorC2ENS_10error_codeEPKc"
    fn system_c(e: usize, c: Code, s: *const u8) {
        system_error(e, c, &utf(s), first(&VT_SYSTEM))
    }

    "_ZNSt3__112system_errorC1ENS_10error_codeERKNS_12basic_stringIcNS_11char_traitsIcEENS_9allocatorIcEEEE"
    | "_ZNSt3__112system_errorC2ENS_10error_codeERKNS_12basic_stringIcNS_11char_traitsIcEENS_9allocatorIcEEEE"
    fn system_s(e: usize, c: Code, s: *const Str<u8>) {
        system_error(
            e,
            c,
            &String::from_utf8_lossy((*s).slice()),
            first(&VT_SYSTEM),
        )
    }

    "_ZNSt3__112system_errorC1ENS_10error_codeE" | "_ZNSt3__112system_errorC2ENS_10error_codeE"
    fn system_n(e: usize, c: Code) {
        system_error(e, c, "", first(&VT_SYSTEM))
    }

    "_ZNSt3__112system_errorC1EiRKNS_14error_categoryEPKc"
    | "_ZNSt3__112system_errorC2EiRKNS_14error_categoryEPKc"
    fn system_ic(e: usize, val: i32, cat: usize, s: *const u8) {
        system_error(e, Code { val, cat }, &utf(s), first(&VT_SYSTEM))
    }

    "_ZNSt3__112system_errorC1EiRKNS_14error_categoryERKNS_12basic_stringIcNS_11char_traitsIcEENS_9allocatorIcEEEE"
    | "_ZNSt3__112system_errorC2EiRKNS_14error_categoryERKNS_12basic_stringIcNS_11char_traitsIcEENS_9allocatorIcEEEE"
    fn system_is(e: usize, val: i32, cat: usize, s: *const Str<u8>) {
        system_s(e, Code { val, cat }, s)
    }

    "_ZNSt3__112system_errorC1EiRKNS_14error_categoryE"
    | "_ZNSt3__112system_errorC2EiRKNS_14error_categoryE"
    fn system_in(e: usize, val: i32, cat: usize) {
        system_error(e, Code { val, cat }, "", first(&VT_SYSTEM))
    }

    "_ZNSt3__120__throw_system_errorEiPKc"
    fn throw_system(code: i32, s: *const u8) -> ! {
        throw_system_error(code, &utf(s))
    }

    "_ZNSt3__18ios_base7failureC1ERKNS_12basic_stringIcNS_11char_traitsIcEENS_9allocatorIcEEEERKNS_10error_codeE"
    | "_ZNSt3__18ios_base7failureC2ERKNS_12basic_stringIcNS_11char_traitsIcEENS_9allocatorIcEEEERKNS_10error_codeE"
    fn failure_s(e: usize, s: *const Str<u8>, c: *const Code) {
        system_error(
            e,
            *c,
            &String::from_utf8_lossy((*s).slice()),
            first(&VT_IOS),
        )
    }

    "_ZNSt3__18ios_base7failureC1EPKcRKNS_10error_codeE"
    | "_ZNSt3__18ios_base7failureC2EPKcRKNS_10error_codeE"
    fn failure_c(e: usize, s: *const u8, c: *const Code) {
        system_error(e, *c, &utf(s), first(&VT_IOS))
    }

    "_ZNSt3__112future_errorC1ENS_10error_codeE" | "_ZNSt3__112future_errorC2ENS_10error_codeE"
    fn future_error(e: usize, c: Code) {
        let s = message(c);
        make(e, first(&VT_FUTURE), s.as_ptr(), s.len());
        write_at(e + 16, c);
    }

    "_ZNSt3__116generic_categoryEv"
    fn generic_category() -> usize {
        &raw const GENERIC as usize
    }

    "_ZNSt3__115system_categoryEv"
    fn system_category() -> usize {
        &raw const SYSTEM as usize
    }

    "_ZNSt3__117iostream_categoryEv"
    fn iostream_category() -> usize {
        &raw const IOSTREAM as usize
    }

    "_ZNSt3__115future_categoryEv"
    fn future_category() -> usize {
        &raw const FUTURE as usize
    }

    "_ZNKSt3__110error_code7messageEv" | "_ZNKSt3__115error_condition7messageEv"
    fn code_message(r: *mut Str<u8>, c: *const Code) -> *mut Str<u8> {
        virt!((*c).cat, 6, (i32) -> (); to r, (*c).val);
        r
    }

    "_ZNKSt3__114error_category23default_error_conditionEi"
    fn default_condition(c: usize, e: i32) -> Code {
        Code { val: e, cat: c }
    }

    "_ZNKSt3__114error_category10equivalentEiRKNS_15error_conditionE"
    fn equal_condition(c: usize, e: i32, o: *const Code) -> bool {
        let m = virt!(c, 3, (i32) -> Code, e);
        m.val == (*o).val && m.cat == (*o).cat
    }

    "_ZNKSt3__114error_category10equivalentERKNS_10error_codeEi"
    fn equal_code(c: usize, o: *const Code, e: i32) -> bool {
        c == (*o).cat && (*o).val == e
    }

    "_ZNSt16nested_exceptionC1Ev" | "_ZNSt16nested_exceptionC2Ev"
    fn nested(e: usize) {
        write_at(e, first(&VT_NESTED));
        super::except::current_exception((e + 8) as *mut usize);
    }

    "_ZNSt16nested_exceptionD1Ev" | "_ZNSt16nested_exceptionD2Ev"
    fn nested_end(e: usize) {
        super::except::ptr_end((e + 8) as *mut usize)
    }

    "_ZNSt16nested_exceptionD0Ev"
    fn nested_delete(e: usize) {
        nested_end(e);
        delete(e)
    }

    "_ZNKSt16nested_exception14rethrow_nestedEv"
    fn rethrow_nested(e: usize) -> ! {
        super::except::rethrow_exception((e + 8) as *const usize)
    }
}

static TI_NESTED: Class = class(c"St16nested_exception");
static VT_NESTED: Shared<[Pointer; 4]> = Shared([
    std::ptr::null(),
    &raw const TI_NESTED as Pointer,
    nested_end as Pointer,
    nested_delete as Pointer,
]);

pub fn nested_constants(v: &mut HashMap<&'static str, usize>) {
    v.insert("_ZTISt16nested_exception", &raw const TI_NESTED as usize);
    v.insert("_ZTVSt16nested_exception", &raw const VT_NESTED as usize);
}
