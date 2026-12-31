use std::collections::HashMap;
use std::sync::atomic::Ordering::*;
use std::sync::atomic::{AtomicI32, AtomicI64, AtomicUsize};

use super::errors::throw_bad_cast;
use super::except::throw_runtime_error;
use super::format::*;
use super::stream::{self, Ios};
use super::text::{self, integer, name, put, put_as, spell, Letter, Str};
use super::types::{first, multi};
use super::{delete, virt, Pointer, Shared, Var};
use crate::util::*;

pub struct Imp {
    refs: AtomicI64,
    name: String,
    facets: Vec<usize>,
}

static CLASSIC: Var<usize> = Var::new(0);
static GLOBAL: AtomicUsize = AtomicUsize::new(0);

#[inline]
pub fn classic_imp() -> usize {
    unsafe { *CLASSIC.pointer() }
}

unsafe fn imp(l: usize) -> &'static Imp {
    &*(read_at::<usize>(l) as *const Imp)
}

#[inline]
pub unsafe fn hold(i: usize) -> usize {
    if i != classic_imp() {
        (*(i as *const Imp)).refs.fetch_add(1, Relaxed);
    }
    i
}

pub unsafe fn let_go(i: usize) {
    if i != classic_imp() && i != 0 && (*(i as *const Imp)).refs.fetch_sub(1, AcqRel) == 1 {
        for f in &(*(i as *const Imp)).facets {
            if *f != 0 {
                facet_release(*f);
            }
        }
        drop(Box::from_raw(i as *mut Imp));
    }
}

pub fn current() -> usize {
    unsafe { hold(GLOBAL.load(Acquire)) }
}

unsafe fn facet_release(f: usize) {
    if (*((f + 8) as *const AtomicI64)).fetch_sub(1, AcqRel) == 0 {
        virt!(f, 2, () -> ());
    }
}

unsafe fn copy_of(i: &Imp, name: String) -> Imp {
    for f in &i.facets {
        if *f != 0 {
            (*((f + 8) as *const AtomicI64)).fetch_add(1, Relaxed);
        }
    }
    Imp {
        refs: AtomicI64::new(1),
        name,
        facets: i.facets.clone(),
    }
}

#[repr(C)]
pub struct FacetId {
    ready: u64,
    number: AtomicI32,
}

const IDS: usize = 18;

static NEXT: AtomicI32 = AtomicI32::new(IDS as i32);

pub static ID: Var<[FacetId; IDS]> = Var::new({
    let mut ids = [const {
        FacetId {
            ready: u64::MAX,
            number: AtomicI32::new(0),
        }
    }; IDS];
    let mut i = 0;
    while i < IDS {
        ids[i].number = AtomicI32::new(i as i32 + 1);
        i += 1;
    }
    ids
});

pub mod nr {
    pub const CTYPE: usize = 2;
    pub const CODECVT: usize = 4;
    pub const NUMPUNCT: usize = 8;
    pub const NUM_GET: usize = 10;
    pub const NUM_PUT: usize = 12;
}

#[inline]
pub unsafe fn facet(i: usize, k: usize) -> usize {
    let facets = (&(*(i as *const Imp)).facets).get(k).copied().unwrap_or(0);
    if facets == 0 {
        throw_bad_cast()
    }
    facets
}

#[inline]
pub fn wide<T: Letter>() -> usize {
    T::WIDE as usize
}

pub const SPACE: u32 = 0x4000;
const PRINT: u32 = 0x40000;
const CNTRL: u32 = 0x200;
const UPPER: u32 = 0x8000;
const LOWER: u32 = 0x1000;
const ALPHA: u32 = 0x100;
const DIGIT: u32 = 0x400;
const PUNCT: u32 = 0x2000;
const XDIGIT: u32 = 0x10000;
const BLANK: u32 = 0x20000;
const GRAPH: u32 = 0x800;

static TABLE: [u32; 256] = {
    let mut t = [0; 256];
    let mut i = 0;
    while i < 128 {
        let letter = i as u8;
        let mut m = 0;
        if letter.is_ascii_uppercase() {
            m |= UPPER | ALPHA;
        }
        if letter.is_ascii_lowercase() {
            m |= LOWER | ALPHA;
        }
        if letter.is_ascii_digit() {
            m |= DIGIT;
        }
        if letter.is_ascii_hexdigit() {
            m |= XDIGIT;
        }
        if letter.is_ascii_punctuation() {
            m |= PUNCT;
        }
        if letter.is_ascii_graphic() {
            m |= GRAPH | PRINT;
        }
        if letter == 32 {
            m |= PRINT;
        }
        if letter == 32 || letter == 9 {
            m |= BLANK;
        }
        if letter == 32 || (letter >= 9 && letter <= 13) {
            m |= SPACE;
        }
        if letter.is_ascii_control() {
            m |= CNTRL;
        }
        t[i] = m;
        i += 1;
    }
    t
};

pub fn mask<T: Letter>(c: T) -> u32 {
    let c = c.code();
    if c < 128 {
        return TABLE[c as usize];
    }
    let Some(letter) = char::from_u32(c).filter(|_| T::WIDE) else {
        return 0;
    };
    let mut m = 0;
    if letter.is_alphabetic() {
        m |= ALPHA;
    }
    if letter.is_uppercase() {
        m |= UPPER;
    }
    if letter.is_lowercase() {
        m |= LOWER;
    }
    if letter.is_whitespace() {
        m |= SPACE;
    }
    if letter.is_control() {
        m |= CNTRL;
    } else {
        m |= PRINT;
        if !letter.is_whitespace() {
            m |= GRAPH;
            if !letter.is_alphanumeric() {
                m |= PUNCT;
            }
        }
    }
    m
}

fn upper<T: Letter>(c: T) -> T {
    let k = c.code();
    if k < 128 {
        return T::from_byte((k as u8).to_ascii_uppercase());
    }
    if !T::WIDE {
        return c;
    }
    char::from_u32(k)
        .map(|c| c.to_uppercase())
        .filter(|u| u.len() == 1)
        .and_then(|mut u| u.next())
        .map_or(c, |u| T::from(u as i32))
}

fn lower<T: Letter>(c: T) -> T {
    let k = c.code();
    if k < 128 {
        return T::from_byte((k as u8).to_ascii_lowercase());
    }
    if !T::WIDE {
        return c;
    }
    char::from_u32(k)
        .map(|c| c.to_lowercase())
        .filter(|u| u.len() == 1)
        .and_then(|mut u| u.next())
        .map_or(c, |u| T::from(u as i32))
}

static TI_FACET: Shared<([Pointer; 3], [Pointer; 2])> = multi(
    c"NSt3__16locale5facetE",
    1 << 32,
    [super::thread::count_type(), 2usize as Pointer],
);

static VT_FACET: Shared<[Pointer; 5]> = Shared([
    std::ptr::null(),
    &raw const TI_FACET as Pointer,
    facet_end as Pointer,
    facet_delete as Pointer,
    facet_zero as Pointer,
]);

unsafe extern "C" fn facet_delete(f: usize) {
    delete(f)
}

const FOREVER: usize = 1 << 40;

macro_rules! facet {
    ($ti:ident $vt:ident $name:literal $n:literal $(
        ($end:ident $delete:ident)
    )? [$($f:expr),* $(,)?]) => {
        pub static $ti: Shared<([Pointer; 3], [Pointer; 2])> = multi(
            const {
                match std::ffi::CStr::from_bytes_with_nul(concat!($name, "\0").as_bytes()) {
                    Ok(s) => s,
                    Err(_) => panic!()
                }
            },
            1 << 32,
            [&raw const TI_FACET as Pointer, 2usize as Pointer]
        );

        pub static $vt: Shared<[Pointer; $n]> = Shared([
            std::ptr::null(),
            &raw const $ti as Pointer,
            facet!(@ facet_end $($end)?) as Pointer,
            facet!(@ facet_delete $($delete)?) as Pointer,
            facet_zero as Pointer,
            $($f as Pointer),*
        ]);
    };
    (@ $a:ident) => {
        $a
    };
    (@ $a:ident $b:ident) => {
        $b
    };
}

facet! {
    TI_CTYPE_C VT_CTYPE_C "NSt3__15ctypeIcEE" 13 (ctype_end ctype_delete) [
        change::<u8, true>, change_all::<u8, true>, change::<u8, false>, change_all::<u8, false>,
        widen::<u8>, widen_all::<u8>, narrow::<u8>, narrow_all::<u8>
    ]
}

facet! {
    TI_CTYPE_W VT_CTYPE_W "NSt3__15ctypeIwEE" 17 [
        is_w, is_all_w, scan_is_w, scan_not_w, change::<i32, true>, change_all::<i32, true>,
        change::<i32, false>, change_all::<i32, false>, widen::<i32>, widen_all::<i32>,
        narrow::<i32>, narrow_all::<i32>
    ]
}

facet! {
    TI_CV_C VT_CV_C "NSt3__17codecvtIcc11__mbstate_tEE" 12 [
        same_out, same_in, unshift, one, yes, same_length, one
    ]
}

facet! {
    TI_CV_W VT_CV_W "NSt3__17codecvtIwc11__mbstate_tEE" 12 [
        encode::<i32>, decode::<i32>, unshift, cv_encoding, never, decode_length::<i32>, cv_max
    ]
}

facet! {
    TI_CV_16 VT_CV_16 "NSt3__17codecvtIDsc11__mbstate_tEE" 12 [
        encode::<u16>, decode::<u16>, unshift, zero, never, decode_length::<u16>, four
    ]
}

facet! {
    TI_CV_32 VT_CV_32 "NSt3__17codecvtIDic11__mbstate_tEE" 12 [
        encode::<u32>, decode::<u32>, unshift, zero, never, decode_length::<u32>, four
    ]
}

facet! { TI_COL_C VT_COL_C "NSt3__17collateIcEE" 8 [collate::<u8>, transform::<u8>, hash::<u8>] }

facet! { TI_COL_W VT_COL_W "NSt3__17collateIwEE" 8 [collate::<i32>, transform::<i32>, hash::<i32>] }

facet! {
    TI_NP_C VT_NP_C "NSt3__18numpunctIcEE" 10 (numpunct_end numpunct_delete) [
        point::<u8>, separator::<u8>, grouping, truename::<u8>, falsename::<u8>
    ]
}

facet! {
    TI_NP_W VT_NP_W "NSt3__18numpunctIwEE" 10 (numpunct_end numpunct_delete) [
        point::<i32>, separator::<i32>, grouping, truename::<i32>, falsename::<i32>
    ]
}

facet! {
    TI_NG_C VT_NG_C "NSt3__17num_getIcNS_19istreambuf_iteratorIcNS_11char_traitsIcEEEEEE" 16 [
        get_bool::<u8>, get_signed::<u8, i64>, get_signed::<u8, i64>, get_unsigned::<u8, u16>,
        get_unsigned::<u8, u32>, get_unsigned::<u8, u64>, get_unsigned::<u8, u64>, get_f32::<u8>,
        get_f64::<u8>, get_f80::<u8>, get_pointer::<u8>
    ]
}

facet! {
    TI_NG_W VT_NG_W "NSt3__17num_getIwNS_19istreambuf_iteratorIwNS_11char_traitsIwEEEEEE" 16 [
        get_bool::<i32>, get_signed::<i32, i64>, get_signed::<i32, i64>, get_unsigned::<i32, u16>,
        get_unsigned::<i32, u32>, get_unsigned::<i32, u64>, get_unsigned::<i32, u64>,
        get_f32::<i32>, get_f64::<i32>, get_f80::<i32>, get_pointer::<i32>
    ]
}

facet! {
    TI_NPUT_C VT_NPUT_C "NSt3__17num_putIcNS_19ostreambuf_iteratorIcNS_11char_traitsIcEEEEEE" 13 [
        put_bool::<u8>, put_signed::<u8>, put_signed::<u8>, put_unsigned::<u8>, put_unsigned::<u8>,
        put_f64::<u8>, put_f80::<u8>, put_pointer::<u8>
    ]
}

facet! {
    TI_NPUT_W VT_NPUT_W "NSt3__17num_putIwNS_19ostreambuf_iteratorIwNS_11char_traitsIwEEEEEE" 13 [
        put_bool::<i32>, put_signed::<i32>, put_signed::<i32>, put_unsigned::<i32>,
        put_unsigned::<i32>, put_f64::<i32>, put_f80::<i32>, put_pointer::<i32>
    ]
}

facet! {
    TI_TP_C VT_TP_C "NSt3__18time_putIcNS_19ostreambuf_it\
        eratorIcNS_11char_traitsIcEEEEEE" 6 [put_time::<u8>]
}

facet! {
    TI_TP_W VT_TP_W "NSt3__18time_putIwNS_19ostreambuf_it\
        eratorIwNS_11char_traitsIwEEEEEE" 6 [put_time::<i32>]
}

facet! {
    TI_TG_C VT_TG_C "NSt3__18time_getIcNS_19istreambuf_iteratorIcNS_11char_traitsIcEEEEEE" 12 [
        date_order, get_time_t::<u8>, get_time_d::<u8>, get_time_w::<u8>, get_time_m::<u8>,
        get_time_y::<u8>, get_time_f::<u8>
    ]
}

facet! {
    TI_TG_W VT_TG_W "NSt3__18time_getIwNS_19istreambuf_iteratorIwNS_11char_traitsIwEEEEEE" 12 [
        date_order, get_time_t::<i32>, get_time_d::<i32>, get_time_w::<i32>, get_time_m::<i32>,
        get_time_y::<i32>, get_time_f::<i32>
    ]
}

static FACETS: Var<[[usize; 6]; IDS]> = Var::new([[0; 6]; IDS]);

pub fn constants(map: &mut HashMap<&'static str, usize>) {
    let tables: [(Pointer, usize, &'static str); IDS] = [
        (
            first(&VT_COL_C),
            &raw const VT_COL_C as usize,
            "7collateIcEE",
        ),
        (
            first(&VT_COL_W),
            &raw const VT_COL_W as usize,
            "7collateIwEE",
        ),
        (
            first(&VT_CTYPE_C),
            &raw const VT_CTYPE_C as usize,
            "5ctypeIcEE",
        ),
        (
            first(&VT_CTYPE_W),
            &raw const VT_CTYPE_W as usize,
            "5ctypeIwEE",
        ),
        (
            first(&VT_CV_C),
            &raw const VT_CV_C as usize,
            "7codecvtIcc11__mbstate_tEE",
        ),
        (
            first(&VT_CV_W),
            &raw const VT_CV_W as usize,
            "7codecvtIwc11__mbstate_tEE",
        ),
        (
            first(&VT_CV_16),
            &raw const VT_CV_16 as usize,
            "7codecvtIDsc11__mbstate_tEE",
        ),
        (
            first(&VT_CV_32),
            &raw const VT_CV_32 as usize,
            "7codecvtIDic11__mbstate_tEE",
        ),
        (
            first(&VT_NP_C),
            &raw const VT_NP_C as usize,
            "8numpunctIcEE",
        ),
        (
            first(&VT_NP_W),
            &raw const VT_NP_W as usize,
            "8numpunctIwEE",
        ),
        (
            first(&VT_NG_C),
            &raw const VT_NG_C as usize,
            "7num_getIcNS_19istreambuf_iteratorIcNS_11char_traitsIcEEEEEE",
        ),
        (
            first(&VT_NG_W),
            &raw const VT_NG_W as usize,
            "7num_getIwNS_19istreambuf_iteratorIwNS_11char_traitsIwEEEEEE",
        ),
        (
            first(&VT_NPUT_C),
            &raw const VT_NPUT_C as usize,
            "7num_putIcNS_19ostreambuf_iteratorIcNS_11char_traitsIcEEEEEE",
        ),
        (
            first(&VT_NPUT_W),
            &raw const VT_NPUT_W as usize,
            "7num_putIwNS_19ostreambuf_iteratorIwNS_11char_traitsIwEEEEEE",
        ),
        (
            first(&VT_TG_C),
            &raw const VT_TG_C as usize,
            "8time_getIcNS_19istreambuf_iteratorIcNS_11char_traitsIcEEEEEE",
        ),
        (
            first(&VT_TG_W),
            &raw const VT_TG_W as usize,
            "8time_getIwNS_19istreambuf_iteratorIwNS_11char_traitsIwEEEEEE",
        ),
        (
            first(&VT_TP_C),
            &raw const VT_TP_C as usize,
            "8time_putIcNS_19ostreambuf_iteratorIcNS_11char_traitsIcEEEEEE",
        ),
        (
            first(&VT_TP_W),
            &raw const VT_TP_W as usize,
            "8time_putIwNS_19ostreambuf_iteratorIwNS_11char_traitsIwEEEEEE",
        ),
    ];
    unsafe {
        let f = &mut *FACETS.pointer();
        for (i, t) in tables.iter().enumerate() {
            f[i][0] = t.0 as usize;
            f[i][1] = FOREVER;
        }
        f[nr::CTYPE][2] = &raw const TABLE as usize;
        numpunct_fill::<u8>(f[nr::NUMPUNCT].as_ptr() as usize, b'.', b',', b"");
        numpunct_fill::<i32>(f[nr::NUMPUNCT + 1].as_ptr() as usize, b'.', b',', b"");
        let i = Box::leak(Box::new(Imp {
            refs: AtomicI64::new(1),
            name: "C".into(),
            facets: f.iter().map(|f| f.as_ptr() as usize).collect(),
        })) as *const Imp as usize;
        *CLASSIC.pointer() = i;
        GLOBAL.store(i, Release);
        for (index, (_, vt, name)) in tables.iter().enumerate() {
            let nested = &name[..name.len() - 1];
            let mut add = |pre: &str, post: &str, a: usize| {
                map.insert(String::leak(format!("{pre}{post}")), a);
            };
            let ti: usize = read_at(vt + 8);
            add("_ZTVNSt3__1", name, *vt);
            add("_ZTINSt3__1", name, ti);
            add("_ZTSNSt3__1", name, read_at(ti + 8));
            add(
                &format!("_ZNSt3__1{nested}"),
                "2idE",
                &raw const (*ID.pointer())[index] as usize,
            );
        }
    }

    for (k, message) in [
        "6do_outERS1_PKwS5_RS5_PcS7_RS7_",
        "5do_inERS1_PKcS5_RS5_PwS7_RS7_",
        "10do_unshiftERS1_PcS4_RS4_",
        "11do_encodingEv",
        "16do_always_noconvEv",
        "9do_lengthERS1_PKcS5_m",
        "13do_max_lengthEv",
    ]
    .iter()
    .enumerate()
    {
        map.insert(
            String::leak(format!("_ZNKSt3__17codecvtIwc11__mbstate_tE{message}")),
            unsafe { read_at(first(&VT_CV_W) as usize + 24 + k * 8) },
        );
    }
    for (name, a) in [
        ("_ZTINSt3__16locale5facetE", &raw const TI_FACET as usize),
        ("_ZTVNSt3__16locale5facetE", &raw const VT_FACET as usize),
        ("_ZNSt3__15ctypeIcE10table_sizeE", {
            static N: usize = 256;
            &raw const N as usize
        }),
    ] {
        map.insert(name, a);
    }

    macro_rules! wide {
        ($c:literal, $t:ty, $($m:literal = $f:expr),*) => {
            $({
                const N: &[u8] = &spell::<{ $m.len() }
                >("", $m, $c);
                map.insert(name(N), $f as *const () as usize);
            })*
        };
    }

    macro_rules! both {
        ($c:literal, $t:ty) => {
            wide!(
                $c,
                $t,
                "_ZNSt3__18numpunctI$EC1Em" = numpunct_new::<$t>,
                "_ZNSt3__18numpunctI$EC2Em" = numpunct_new::<$t>,
                "_ZNSt3__18numpunctI$ED0Ev" = numpunct_delete,
                "_ZNSt3__18numpunctI$ED1Ev" = numpunct_end,
                "_ZNSt3__18numpunctI$ED2Ev" = numpunct_end,
                "_ZNKSt3__18numpunctI$E16do_decimal_pointEv" = point::<$t>,
                "_ZNKSt3__18numpunctI$E16do_thousands_sepEv" = separator::<$t>,
                "_ZNKSt3__18numpunctI$E11do_groupingEv" = grouping,
                "_ZNKSt3__18numpunctI$E11do_truenameEv" = truename::<$t>,
                "_ZNKSt3__18numpunctI$E12do_falsenameEv" = falsename::<$t>,
                "_ZNKSt3__17collateI$E10do_compareEPK$S3_S3_S3_" = collate::<$t>,
                "_ZNKSt3__17collateI$E12do_transformEPK$S3_" = transform::<$t>,
                "_ZNKSt3__17collateI$E7do_hashEPK$S3_" = hash::<$t>,
                "_ZNKSt3__18time_putI$NS_19ostreambuf_iteratorI$NS_11char_traitsI$EEEEE3putES4_RNS_8ios_baseE$PK2tmPK$SC_" = put_time_pattern::<$t>,
                "_ZNKSt3__18time_getI$NS_19istreambuf_iteratorI$NS_11char_traitsI$EEEEE3getES4_S4_RNS_8ios_baseERjP2tmPK$SC_" = get_time_pattern::<$t>
            )
        };
    }
    both!("c", u8);
    both!("w", i32);
}

unsafe extern "C" fn ctype_end(f: usize) {
    if read_at::<u8>(f + 24) != 0 && read_at::<usize>(f + 16) != 0 {
        delete(read_at(f + 16));
    }
}

unsafe extern "C" fn ctype_delete(f: usize) {
    ctype_end(f);
    delete(f)
}

unsafe extern "C" fn change<T: Letter, const UP: bool>(_f: usize, c: T) -> T {
    if UP {
        upper(c)
    } else {
        lower(c)
    }
}

unsafe extern "C" fn change_all<T: Letter, const UP: bool>(
    _f: usize,
    mut a: *mut T,
    e: *const T,
) -> *const T {
    while (a as *const T) < e {
        *a = if UP { upper(*a) } else { lower(*a) };
        a = a.add(1);
    }
    e
}

unsafe extern "C" fn widen<T: Letter>(_f: usize, c: u8) -> T {
    T::from_byte(c)
}

unsafe extern "C" fn widen_all<T: Letter>(
    _f: usize,
    mut a: *const u8,
    e: *const u8,
    mut to: *mut T,
) -> *const u8 {
    while a < e {
        *to = T::from_byte(*a);
        a = a.add(1);
        to = to.add(1);
    }
    e
}

unsafe extern "C" fn narrow<T: Letter>(_f: usize, c: T, other: u8) -> u8 {
    if c.code() < 128 {
        c.code() as u8
    } else {
        other
    }
}

unsafe extern "C" fn narrow_all<T: Letter>(
    f: usize,
    mut a: *const T,
    e: *const T,
    other: u8,
    mut to: *mut u8,
) -> *const T {
    while a < e {
        *to = narrow(f, *a, other);
        a = a.add(1);
        to = to.add(1);
    }
    e
}

unsafe extern "C" fn is_w(_f: usize, m: u32, c: i32) -> bool {
    mask(c) & m != 0
}

unsafe extern "C" fn is_all_w(
    _f: usize,
    mut a: *const i32,
    e: *const i32,
    mut to: *mut u32,
) -> *const i32 {
    while a < e {
        *to = mask(*a);
        a = a.add(1);
        to = to.add(1);
    }
    e
}

unsafe extern "C" fn scan_is_w(_f: usize, m: u32, mut a: *const i32, e: *const i32) -> *const i32 {
    while a < e && mask(*a) & m == 0 {
        a = a.add(1);
    }
    a
}

unsafe extern "C" fn scan_not_w(_f: usize, m: u32, mut a: *const i32, e: *const i32) -> *const i32 {
    while a < e && mask(*a) & m != 0 {
        a = a.add(1);
    }
    a
}

pub trait Unit: Copy {
    const MAX: u32;

    fn get(self) -> u32;
    fn put(v: u32) -> Self;
}

impl Unit for i32 {
    const MAX: u32 = 0x10ffff;

    fn get(self) -> u32 {
        self as u32
    }

    fn put(v: u32) -> i32 {
        v as i32
    }
}

impl Unit for u32 {
    const MAX: u32 = 0x10ffff;

    fn get(self) -> u32 {
        self
    }

    fn put(v: u32) -> u32 {
        v
    }
}

impl Unit for u16 {
    const MAX: u32 = 0xffff;

    fn get(self) -> u32 {
        self as u32
    }

    fn put(v: u32) -> u16 {
        v as u16
    }
}

unsafe fn bytes_only(f: usize) -> bool {
    read_at::<usize>(f) == first(&VT_CV_W) as usize && read_at::<usize>(f + 16) == 0
}

#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn encode<U: Unit>(
    f: usize,
    _st: usize,
    mut a: *const U,
    e: *const U,
    a_next: *mut *const U,
    mut o: *mut u8,
    oe: *mut u8,
    o_next: *mut *mut u8,
) -> i32 {
    let raw = bytes_only(f);
    let mut result = 0;
    while a < e {
        let mut c = (*a).get();
        let mut used = 1;
        if U::MAX == 0xffff && (0xd800..0xdc00).contains(&c) {
            if a.add(1) >= e {
                result = 1;
                break;
            }
            let d = (*a.add(1)).get();
            if !(0xdc00..0xe000).contains(&d) {
                result = 2;
                break;
            }
            c = 0x10000 + ((c - 0xd800) << 10) + (d - 0xdc00);
            used = 2;
        }
        let mut b = [0u8; 4];
        let bytes: &[u8] = if raw {
            if c > 255 {
                result = 2;
                break;
            }
            b[0] = c as u8;
            &b[..1]
        } else {
            let Some(letter) = char::from_u32(c) else {
                result = 2;
                break;
            };
            letter.encode_utf8(&mut b).as_bytes()
        };
        if (oe as usize - o as usize) < bytes.len() {
            result = 1;
            break;
        }
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), o, bytes.len());
        o = o.add(bytes.len());
        a = a.add(used);
    }
    *a_next = a;
    *o_next = o;
    result
}

fn utf8(bytes: &[u8]) -> Result<(u32, usize), i32> {
    let byte = bytes[0];
    if byte < 0x80 {
        return Ok((byte as u32, 1));
    }
    let count = match byte {
        0xc2..=0xdf => 2,
        0xe0..=0xef => 3,
        0xf0..=0xf4 => 4,
        _ => return Err(2),
    };
    let mut value = byte as u32 & (0x7f >> count);
    for i in 1..count {
        let Some(letter) = bytes.get(i) else {
            return Err(1);
        };
        let low = match (byte, i) {
            (0xe0, 1) => 0xa0,
            (0xf0, 1) => 0x90,
            _ => 0x80,
        };
        let high = match (byte, i) {
            (0xed, 1) => 0x9f,
            (0xf4, 1) => 0x8f,
            _ => 0xbf,
        };
        if *letter < low || *letter > high {
            return Err(2);
        }
        value = value << 6 | (*letter as u32 & 0x3f);
    }
    Ok((value, count))
}

#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn decode<U: Unit>(
    f: usize,
    _st: usize,
    mut a: *const u8,
    e: *const u8,
    a_next: *mut *const u8,
    mut o: *mut U,
    oe: *mut U,
    o_next: *mut *mut U,
) -> i32 {
    let raw = bytes_only(f);
    let mut result = 0;
    while a < e {
        if o >= oe {
            result = 1;
            break;
        }
        let (c, n) = if raw {
            (*a as u32, 1)
        } else {
            match utf8(std::slice::from_raw_parts(a, e as usize - a as usize)) {
                Ok(x) => x,
                Err(x) => {
                    result = x;
                    break;
                }
            }
        };
        if c > U::MAX {
            if o.add(1) >= oe {
                result = 1;
                break;
            }
            *o = U::put(0xd800 + ((c - 0x10000) >> 10));
            o = o.add(1);
            *o = U::put(0xdc00 + (c & 0x3ff));
        } else {
            *o = U::put(c);
        }
        o = o.add(1);
        a = a.add(n);
    }
    *a_next = a;
    *o_next = o;
    result
}

unsafe extern "C" fn decode_length<U: Unit>(
    f: usize,
    _st: usize,
    a: *const u8,
    e: *const u8,
    most: usize,
) -> i32 {
    let raw = bytes_only(f);
    let bytes = std::slice::from_raw_parts(a, e as usize - a as usize);
    let (mut i, mut n) = (0, 0);
    while i < bytes.len() && n < most {
        let (c, k) = if raw {
            (0, 1)
        } else {
            match utf8(&bytes[i..]) {
                Ok(x) => x,
                Err(_) => break,
            }
        };
        let w = if c > U::MAX { 2 } else { 1 };
        if n + w > most {
            break;
        }
        n += w;
        i += k;
    }
    i as i32
}

#[allow(clippy::too_many_arguments)]
unsafe extern "C" fn same_out(
    _f: usize,
    _s: usize,
    a: usize,
    _e: usize,
    a_next: *mut usize,
    o: usize,
    _oe: usize,
    o_next: *mut usize,
) -> i32 {
    *a_next = a;
    *o_next = o;
    3
}

#[allow(clippy::too_many_arguments)]
unsafe extern "C" fn same_in(
    _f: usize,
    _s: usize,
    a: usize,
    _e: usize,
    a_next: *mut usize,
    o: usize,
    _oe: usize,
    o_next: *mut usize,
) -> i32 {
    *a_next = a;
    *o_next = o;
    3
}

unsafe extern "C" fn same_length(_f: usize, _s: usize, a: usize, e: usize, most: usize) -> i32 {
    (e - a).min(most) as i32
}

unsafe extern "C" fn unshift(f: usize, _s: usize, to: usize, _e: usize, next: *mut usize) -> i32 {
    *next = to;
    if read_at::<usize>(f) == first(&VT_CV_W) as usize {
        0
    } else {
        3
    }
}

unsafe extern "C" fn one(_f: usize) -> i32 {
    1
}

unsafe extern "C" fn zero(_f: usize) -> i32 {
    0
}

unsafe extern "C" fn four(_f: usize) -> i32 {
    4
}

unsafe extern "C" fn yes(_f: usize) -> bool {
    true
}

unsafe extern "C" fn never(_f: usize) -> bool {
    false
}

unsafe extern "C" fn cv_encoding(f: usize) -> i32 {
    bytes_only(f) as i32
}

unsafe extern "C" fn cv_max(f: usize) -> i32 {
    if bytes_only(f) {
        1
    } else {
        4
    }
}

unsafe fn range<'a, T>(a: *const T, e: *const T) -> &'a [T] {
    if a == e {
        &[]
    } else {
        std::slice::from_raw_parts(a, (e as usize - a as usize) / size_of::<T>())
    }
}

unsafe extern "C" fn collate<T: Letter>(
    _f: usize,
    a: *const T,
    ae: *const T,
    b: *const T,
    be: *const T,
) -> i32 {
    match range(a, ae).cmp(range(b, be)) {
        std::cmp::Ordering::Less => -1,
        std::cmp::Ordering::Equal => 0,
        _ => 1,
    }
}

unsafe extern "C" fn transform<T: Letter>(
    string: *mut Str<T>,
    _f: usize,
    a: *const T,
    e: *const T,
) -> *mut Str<T> {
    let s = range(a, e);
    Str::init(string, s.as_ptr(), s.len());
    string
}

unsafe extern "C" fn hash<T: Letter>(_f: usize, a: *const T, e: *const T) -> i64 {
    range(a, e).iter().fold(0xcbf2_9ce4_8422_2325u64, |h, c| {
        (h ^ c.code() as u64).wrapping_mul(0x100_0000_01b3)
    }) as i64
}

unsafe fn numpunct_fill<T: Letter>(f: usize, point: u8, sep: u8, groups: &[u8]) {
    write_at(f + 16, T::from_byte(point));
    write_at(f + 16 + size_of::<T>(), T::from_byte(sep));
    Str::init((f + 24) as *mut Str<u8>, groups.as_ptr(), groups.len());
}

unsafe extern "C" fn numpunct_new<T: Letter>(f: usize, refs: usize) {
    write_at(
        f,
        if T::WIDE {
            first(&VT_NP_W)
        } else {
            first(&VT_NP_C)
        },
    );
    write_at(f + 8, refs as i64 - 1);
    numpunct_fill::<T>(f, b'.', b',', b"");
}

unsafe extern "C" fn numpunct_end(f: usize) {
    text::end((f + 24) as *mut Str<u8>)
}

unsafe extern "C" fn numpunct_delete(f: usize) {
    numpunct_end(f);
    delete(f)
}

unsafe extern "C" fn point<T: Letter>(f: usize) -> T {
    read_at(f + 16)
}

unsafe extern "C" fn separator<T: Letter>(f: usize) -> T {
    read_at(f + 16 + size_of::<T>())
}

unsafe extern "C" fn grouping(string: *mut Str<u8>, f: usize) -> *mut Str<u8> {
    let g = &*((f + 24) as *const Str<u8>);
    Str::init(string, g.data(), g.len());
    string
}

unsafe extern "C" fn truename<T: Letter>(r: *mut Str<T>, _f: usize) -> *mut Str<T> {
    put_as(r, b"true")
}

unsafe extern "C" fn falsename<T: Letter>(r: *mut Str<T>, _f: usize) -> *mut Str<T> {
    put_as(r, b"false")
}

struct Punct<T> {
    point: T,
    sep: T,
    groups: Vec<u8>,
}

unsafe fn punct<T: Letter>(i: usize) -> Punct<T> {
    if i == classic_imp() {
        return Punct {
            point: T::from_byte(b'.'),
            sep: T::from_byte(b','),
            groups: vec![],
        };
    }
    let f = facet(i, nr::NUMPUNCT + wide::<T>());
    let mut empty = Str::<u8>::EMPTY;
    virt!(f, 5, () -> (); to &mut empty);
    let groups = empty.slice().to_vec();
    text::end(&mut empty);
    Punct {
        point: virt!(f, 3, () -> T),
        sep: virt!(f, 4, () -> T),
        groups,
    }
}

unsafe fn truth<T: Letter>(i: usize, v: bool) -> Vec<T> {
    let mut empty = Str::<T>::EMPTY;
    let f = facet(i, nr::NUMPUNCT + wide::<T>());
    virt!(f, if v { 6 } else { 7 }, () -> (); to &mut empty);
    let r = empty.slice().to_vec();
    text::end(&mut empty);
    r
}

fn group(bytes: &[u8], k: usize) -> Option<usize> {
    let n = *bytes.get(k).or(bytes.last())?;
    if n == 0 || n >= 127 {
        None
    } else {
        Some(n as usize)
    }
}

unsafe fn put_number<T: Letter>(
    b: usize,
    ios: *mut Ios,
    fill: T,
    bytes: &[u8],
    k: usize,
    whole: usize,
) -> usize {
    let split = if matches!(bytes[0], b'+' | b'-') {
        1
    } else {
        k
    };
    let i = (*ios).loc;
    if i == classic_imp() {
        if !T::WIDE {
            let s = std::slice::from_raw_parts(bytes.as_ptr() as *const T, bytes.len());
            return stream::padded(b, ios, fill, s, split);
        }
    }
    let p = punct::<T>(i);
    let mut o: Vec<T> = Vec::with_capacity(bytes.len() * 2);
    o.extend(bytes[..k].iter().map(|c| T::from_byte(*c)));
    let int = &bytes[k..whole];
    if group(&p.groups, 0).is_some() && int.iter().all(|c| c.is_ascii_hexdigit()) {
        let mut r: Vec<T> = vec![];
        let (mut g, mut n) = (0, 0);
        for letter in int.iter().rev() {
            if group(&p.groups, g) == Some(n) {
                r.push(p.sep);
                g += 1;
                n = 0;
            }
            r.push(T::from_byte(*letter));
            n += 1;
        }
        o.extend(r.iter().rev());
    } else {
        o.extend(int.iter().map(|c| T::from_byte(*c)));
    }
    o.extend(bytes[whole..].iter().map(|letter| {
        if *letter == b'.' {
            p.point
        } else {
            T::from_byte(*letter)
        }
    }));
    stream::padded(b, ios, fill, &o, split)
}

pub unsafe fn put_integer<T: Letter>(
    b: usize,
    ios: *mut Ios,
    fill: T,
    value: u64,
    neg: bool,
    signed: bool,
) -> usize {
    let mut o = Out::new();
    let k = int(&mut o, value, neg, signed, (*ios).flags);
    put_number(b, ios, fill, o.get(), k, o.get().len())
}

unsafe extern "C" fn put_bool<T: Letter>(
    f: usize,
    b: usize,
    ios: *mut Ios,
    fill: T,
    v: bool,
) -> usize {
    if (*ios).flags & BOOLALPHA == 0 {
        return virt!(
            f,
            6,
            (usize, *mut Ios, T, u64) -> usize,
            b,
            ios,
            fill,
            v as u64
        );
    }
    let s = truth::<T>((*ios).loc, v);
    if b != 0 && stream::sputn(b, s.as_ptr(), s.len()) == s.len() {
        b
    } else {
        0
    }
}

pub unsafe extern "C" fn put_signed<T: Letter>(
    _f: usize,
    b: usize,
    ios: *mut Ios,
    fill: T,
    value: i64,
) -> usize {
    let dec = (*ios).flags & (OCT | HEX) == 0;
    put_integer(
        b,
        ios,
        fill,
        if dec {
            value.unsigned_abs()
        } else {
            value as u64
        },
        dec && value < 0,
        true,
    )
}

pub unsafe extern "C" fn put_unsigned<T: Letter>(
    _f: usize,
    b: usize,
    ios: *mut Ios,
    fill: T,
    v: u64,
) -> usize {
    put_integer(b, ios, fill, v, false, false)
}

pub unsafe extern "C" fn put_f64<T: Letter>(
    _f: usize,
    b: usize,
    ios: *mut Ios,
    fill: T,
    value: f64,
) -> usize {
    let mut out = Out::new();
    let k = float(&mut out, value, (*ios).flags, (*ios).precision);
    let bytes = out.get();
    let whole = bytes[k..]
        .iter()
        .position(|c| !c.is_ascii_digit())
        .map_or(bytes.len(), |i| k + i);
    put_number(b, ios, fill, bytes, k, whole)
}

unsafe extern "C" fn put_f80<T: Letter>(
    f: usize,
    b: usize,
    ios: *mut Ios,
    fill: T,
    long: Long,
) -> usize {
    extern "C" {
        fn snprintf(b: *mut u8, n: usize, f: *const u8, ...) -> i32;
    }
    let i = &*ios;
    let (fixed, sci, up) = (
        i.flags & FIXED != 0,
        i.flags & SCIENTIFIC != 0,
        i.flags & UPPERCASE != 0,
    );
    if fixed && sci {
        return put_f64(f, b, ios, fill, from_long(long.0[0], long.0[1] as u16));
    }
    let mut bytes = vec![b'%'];
    if i.flags & SHOWPOS != 0 {
        bytes.push(b'+');
    }
    if i.flags & SHOWPOINT != 0 {
        bytes.push(b'#');
    }
    bytes.extend(b".*L");
    let letter = if fixed {
        b'f'
    } else if sci {
        b'e'
    } else {
        b'g'
    };
    bytes.extend([if up { letter - 32 } else { letter }, 0]);
    let mut out = vec![0u8; 64];
    loop {
        let n = snprintf(
            out.as_mut_ptr(),
            out.len(),
            bytes.as_ptr(),
            i.precision as i32,
            0usize,
            0usize,
            long.0[0],
            long.0[1],
        ) as usize;
        if n < out.len() {
            out.truncate(n);
            break;
        }
        out.resize(n + 1, 0);
    }
    let k = matches!(out[0], b'+' | b'-') as usize;
    let whole = out[k..]
        .iter()
        .position(|c| !c.is_ascii_digit())
        .map_or(out.len(), |i| k + i);
    put_number(b, ios, fill, &out, k, whole)
}

unsafe extern "C" fn put_pointer<T: Letter>(
    _f: usize,
    b: usize,
    ios: *mut Ios,
    fill: T,
    v: usize,
) -> usize {
    let mut out = Out::new();
    let _ = std::fmt::Write::write_fmt(&mut out, format_args!("{v:#x}"));
    let s: Vec<T> = out.get().iter().map(|c| T::from_byte(*c)).collect();
    stream::padded(b, ios, fill, &s, 2)
}

const EOF: u32 = 2;
const FAIL: u32 = 4;

unsafe fn finish<T: Letter>(mut b: usize, mut e: usize, err: *mut u32) -> usize {
    let (x, y) = (stream::at_end::<T>(&mut b), stream::at_end::<T>(&mut e));
    if x == y {
        *err |= EOF;
    }
    b
}

fn groups_fit(bytes: &[u8], found: &[usize]) -> bool {
    if bytes.is_empty() || found.len() < 2 {
        return true;
    }
    let count = found.len();
    (0..count).all(|k| {
        let have = found[count - 1 - k];
        match group(bytes, k) {
            None => true,
            Some(want) => {
                if k == count - 1 {
                    have > 0 && have <= want
                } else {
                    have == want
                }
            }
        }
    })
}

unsafe fn read_integer<T: Letter>(
    b: &mut usize,
    e: &mut usize,
    ios: *mut Ios,
    err: *mut u32,
) -> Option<(bool, u128)> {
    let p = punct::<T>((*ios).loc);
    let base = match (*ios).flags & (DEC | OCT | HEX) {
        OCT => 8,
        HEX => 16,
        0 => 0,
        _ => 10,
    };
    let mut s = [0u8; 200];
    let mut count = 0;
    let mut found = vec![];
    let mut run = 0;
    let mut many = false;
    while stream::at_end::<T>(b) != stream::at_end::<T>(e) {
        let c = stream::peek::<T>(*b);
        if !p.groups.is_empty() && c == p.sep {
            found.push(run);
            run = 0;
            stream::skip::<T>(*b);
            continue;
        }
        let k = c.code();
        if k > 127 {
            break;
        }
        let k = k as u8;
        let sign = count > 0 && !s[0].is_ascii_digit();
        let bytes = &s[sign as usize..count];
        let now = match (base, bytes) {
            (0, [b'0', b'x' | b'X', ..]) => 16,
            (0, [b'0', ..]) => 8,
            (0, _) => 10,
            _ => base,
        };
        let ok = match k {
            b'+' | b'-' => count == 0 && run == 0,
            b'x' | b'X' => (base == 16 || base == 0) && bytes == b"0",
            b'0'..=b'9' => now != 8 || k < b'8',
            b'a'..=b'f' | b'A'..=b'F' => now == 16,
            _ => false,
        };
        if !ok {
            break;
        }
        if count < 199 {
            s[count] = k;
            count += 1;
        } else {
            many = true;
        }
        if k.is_ascii_hexdigit() {
            run += 1;
        } else {
            run = 0;
        }
        stream::skip::<T>(*b);
    }
    if !found.is_empty() {
        found.push(run);
    }
    let (r, used) = integer(&s[..count], base);
    *b = finish::<T>(*b, *e, err);
    if !groups_fit(&p.groups, &found) {
        *err |= FAIL;
    }
    if used != count || r.is_none() {
        *err |= FAIL;
        return None;
    }
    if many {
        return Some((r?.0, u128::MAX));
    }
    r
}

pub unsafe extern "C" fn get_signed<T: Letter, N: TryFrom<i64>>(
    _f: usize,
    mut b: usize,
    mut e: usize,
    ios: *mut Ios,
    err: *mut u32,
    v: *mut N,
) -> usize {
    let result = match read_integer::<T>(&mut b, &mut e, ios, err) {
        None => 0,
        Some((neg, m)) => {
            let most = if neg { 1u128 << 63 } else { (1 << 63) - 1 };
            if m > most {
                *err |= FAIL;
                if neg {
                    i64::MIN
                } else {
                    i64::MAX
                }
            } else if neg {
                (m as i64).wrapping_neg()
            } else {
                m as i64
            }
        }
    };
    if let Ok(r) = N::try_from(result) {
        *v = r;
    }
    b
}

pub trait Unsigned: Copy {
    const MAX: u128;

    fn cut(v: u64) -> Self;
}

impl Unsigned for u16 {
    const MAX: u128 = u16::MAX as u128;

    fn cut(v: u64) -> u16 {
        v as u16
    }
}

impl Unsigned for u32 {
    const MAX: u128 = u32::MAX as u128;

    fn cut(v: u64) -> u32 {
        v as u32
    }
}

impl Unsigned for u64 {
    const MAX: u128 = u64::MAX as u128;

    fn cut(v: u64) -> u64 {
        v
    }
}

pub unsafe extern "C" fn get_unsigned<T: Letter, N: Unsigned>(
    _f: usize,
    mut b: usize,
    mut e: usize,
    ios: *mut Ios,
    err: *mut u32,
    v: *mut N,
) -> usize {
    *v = match read_integer::<T>(&mut b, &mut e, ios, err) {
        None => N::cut(0),
        Some((neg, m)) => {
            if m > N::MAX {
                *err |= FAIL;
                N::cut(u64::MAX)
            } else {
                N::cut(if neg {
                    (m as u64).wrapping_neg()
                } else {
                    m as u64
                })
            }
        }
    };
    b
}

unsafe extern "C" fn get_pointer<T: Letter>(
    _f: usize,
    mut b: usize,
    mut e: usize,
    ios: *mut Ios,
    err: *mut u32,
    v: *mut usize,
) -> usize {
    let old = (*ios).flags;
    (*ios).flags = old & !(DEC | OCT) | HEX;
    let integer = read_integer::<T>(&mut b, &mut e, ios, err);
    (*ios).flags = old;
    *v = match integer {
        Some((_, m)) if m <= u64::MAX as u128 => m as usize,
        _ => {
            *err |= FAIL;
            0
        }
    };
    b
}

unsafe fn read_float<T: Letter>(
    b: &mut usize,
    e: &mut usize,
    ios: *mut Ios,
    err: *mut u32,
) -> Option<Vec<u8>> {
    let p = punct::<T>((*ios).loc);
    let mut bytes: Vec<u8> = Vec::with_capacity(40);
    let mut found = vec![];
    let mut run = 0;
    let (mut whole, mut exp) = (true, b'E');
    while stream::at_end::<T>(b) != stream::at_end::<T>(e) {
        let c = stream::peek::<T>(*b);
        if whole && !p.groups.is_empty() && c == p.sep {
            found.push(run);
            run = 0;
            stream::skip::<T>(*b);
            continue;
        }
        let k = if c == p.point {
            b'.'
        } else if c.code() < 128 && c.code() != 46 {
            c.code() as u8
        } else {
            break;
        };

        match k {
            b'.' if whole => {}
            b'+' | b'-' if bytes.last().is_none_or(|l| l & 0x5f == exp) => {}
            b'x' | b'X' => exp = b'P',
            b'0'..=b'9' | b'a'..=b'f' | b'A'..=b'F' | b'p' | b'P' | b'i' | b'I' | b'n' | b'N' => {}
            _ => break,
        }
        if whole && (k == b'.' || k & 0x5f == exp) {
            whole = false;
            if !found.is_empty() {
                found.push(run);
            }
        } else if k.is_ascii_hexdigit() {
            run += 1;
        }
        bytes.push(k);
        stream::skip::<T>(*b);
    }
    if whole && !found.is_empty() {
        found.push(run);
    }
    *b = finish::<T>(*b, *e, err);
    if !groups_fit(&p.groups, &found) {
        *err |= FAIL;
    }
    if bytes.is_empty() {
        *err |= FAIL;
        return None;
    }
    Some(bytes)
}

fn to_double(bytes: &[u8]) -> Option<(f64, bool)> {
    extern "C" {
        fn strtod(p: *const u8, e: *mut *const u8) -> f64;
    }
    let text = std::str::from_utf8(bytes).ok()?;
    let digits = text.trim_start_matches(['+', '-']);
    if digits.starts_with("0x") || digits.starts_with("0X") {
        let mut data = bytes.to_vec();
        data.push(0);
        let mut e = std::ptr::null();
        let v = unsafe { strtod(data.as_ptr(), &mut e) };
        return (e as usize == data.as_ptr() as usize + bytes.len())
            .then_some((v, v.is_infinite()));
    }
    let value: f64 = text.parse().ok()?;
    let named = digits.starts_with(['i', 'I', 'n', 'N']);
    Some((
        value,
        !named
            && (value.is_infinite()
                || value == 0.0
                    && text
                        .split(['e', 'E'])
                        .next()
                        .unwrap()
                        .bytes()
                        .any(|c| (b'1'..=b'9').contains(&c))),
    ))
}

unsafe extern "C" fn get_f64<T: Letter>(
    _f: usize,
    mut b: usize,
    mut e: usize,
    ios: *mut Ios,
    err: *mut u32,
    value: *mut f64,
) -> usize {
    *value = match read_float::<T>(&mut b, &mut e, ios, err).map(|s| to_double(&s)) {
        None => 0.0,
        Some(None) => {
            *err |= FAIL;
            0.0
        }
        Some(Some((x, lost))) => {
            if lost {
                *err |= FAIL;
            }
            x
        }
    };
    b
}

unsafe extern "C" fn get_f32<T: Letter>(
    _f: usize,
    mut b: usize,
    mut e: usize,
    ios: *mut Ios,
    err: *mut u32,
    value: *mut f32,
) -> usize {
    *value = match read_float::<T>(&mut b, &mut e, ios, err).map(|bytes| {
        (
            std::str::from_utf8(&bytes)
                .ok()
                .and_then(|t| t.parse::<f32>().ok()),
            to_double(&bytes),
        )
    }) {
        None => 0.0,
        Some((_, None)) => {
            *err |= FAIL;
            0.0
        }
        Some((x, Some((d, lost)))) => {
            let x = x.unwrap_or(d as f32);
            if lost || x.is_infinite() && d.is_finite() || x == 0.0 && d != 0.0 {
                *err |= FAIL;
            }
            x
        }
    };
    b
}

unsafe extern "C" fn get_f80<T: Letter>(
    _f: usize,
    mut b: usize,
    mut e: usize,
    ios: *mut Ios,
    err: *mut u32,
    list: *mut [u8; 10],
) -> usize {
    extern "C" {
        fn strtold();
    }
    let float = read_float::<T>(&mut b, &mut e, ios, err);
    *list = [0; 10];
    let Some(mut bytes) = float else { return b };
    bytes.push(0);
    let mut end = 0usize;
    let mut x = [0u8; 10];
    let old = std::mem::replace(&mut *crate::mac::system::__error(), 0);
    std::arch::asm!(
        "call {f}",
        "fstp tbyte ptr [r12]",
        f = in(reg) strtold as *const () as usize,
        in("r12") x.as_mut_ptr(),
        in("rdi") bytes.as_ptr(),
        in("rsi") &mut end,
        clobber_abi("C")
    );
    let error = std::mem::replace(&mut *crate::mac::system::__error(), old);
    if end != bytes.as_ptr() as usize + bytes.len() - 1 {
        *err |= FAIL;
    } else {
        *list = x;
        if error == 34 {
            *err |= FAIL;
        }
    }
    b
}

unsafe extern "C" fn get_bool<T: Letter>(
    f: usize,
    mut b: usize,
    mut e: usize,
    ios: *mut Ios,
    err: *mut u32,
    v: *mut bool,
) -> usize {
    if (*ios).flags & BOOLALPHA == 0 {
        let mut number = -1i64;
        let b = virt!(
            f,
            4,
            (usize, usize, *mut Ios, *mut u32, *mut i64) -> usize,
            b,
            e,
            ios,
            err,
            &mut number
        );
        *v = number != 0;
        if number != 0 && number != 1 {
            *err = FAIL;
        }
        return b;
    }
    let names = [truth::<T>((*ios).loc, true), truth::<T>((*ios).loc, false)];
    let mut alive = [true; 2];
    let mut n = 0;
    let mut hit = None;
    while stream::at_end::<T>(&mut b) != stream::at_end::<T>(&mut e) {
        let c = stream::peek::<T>(b);
        let next = [0, 1].map(|i| alive[i] && names[i].get(n) == Some(&c));
        if next == [false; 2] {
            break;
        }
        alive = next;
        n += 1;
        stream::skip::<T>(b);
        hit = [0, 1]
            .into_iter()
            .find(|i| alive[*i] && names[*i].len() == n);
        if hit.is_some() && alive.iter().filter(|a| **a).count() == 1 {
            break;
        }
    }
    *v = hit == Some(0);
    if hit.is_none() {
        *err |= FAIL;
    }
    finish::<T>(b, e, err)
}

unsafe extern "C" fn put_time<T: Letter>(
    _f: usize,
    b: usize,
    _ios: *mut Ios,
    _fill: T,
    t: usize,
    form: u8,
    extra: u8,
) -> usize {
    extern "C" {
        fn strftime(o: *mut u8, n: usize, f: *const u8, t: usize) -> usize;
    }
    let p = if extra != 0 {
        [b'%', extra, form, 0]
    } else {
        [b'%', form, 0, 0]
    };
    let mut o = [0u8; 200];
    let count = strftime(o.as_mut_ptr(), 200, p.as_ptr(), t);
    let s: Vec<T> = String::from_utf8_lossy(&o[..count])
        .chars()
        .flat_map(|letter| {
            if T::WIDE {
                vec![T::from(letter as i32)]
            } else {
                let mut u = [0; 4];
                letter
                    .encode_utf8(&mut u)
                    .bytes()
                    .map(T::from_byte)
                    .collect()
            }
        })
        .collect();
    if b != 0 && stream::sputn(b, s.as_ptr(), count.min(s.len())) == s.len() {
        b
    } else {
        0
    }
}

unsafe extern "C" fn put_time_pattern<T: Letter>(
    f: usize,
    mut b: usize,
    ios: *mut Ios,
    fill: T,
    t: usize,
    mut p: *const T,
    e: *const T,
) -> usize {
    while p < e {
        let c = *p;
        p = p.add(1);
        if c.code() != 37 {
            if b != 0 && stream::sputn(b, &c, 1) != 1 {
                b = 0;
            }
            continue;
        }
        if p == e {
            if b != 0 && stream::sputn(b, &c, 1) != 1 {
                b = 0;
            }
            break;
        }
        let mut form = (*p).code() as u8;
        p = p.add(1);
        let mut extra = 0;
        if (form == b'E' || form == b'O') && p < e {
            extra = form;
            form = (*p).code() as u8;
            p = p.add(1);
        }
        b = virt!(
            f,
            3,
            (usize, *mut Ios, T, usize, u8, u8) -> usize,
            b,
            ios,
            fill,
            t,
            form,
            extra
        );
    }
    b
}

const DAYS: [&str; 7] = [
    "sunday",
    "monday",
    "tuesday",
    "wednesday",
    "thursday",
    "friday",
    "saturday",
];

const MONTHS: [&str; 12] = [
    "january",
    "february",
    "march",
    "april",
    "may",
    "june",
    "july",
    "august",
    "september",
    "october",
    "november",
    "december",
];

mod tm {
    pub const SEC: usize = 0;
    pub const MIN: usize = 1;
    pub const HOUR: usize = 2;
    pub const DAY: usize = 3;
    pub const MON: usize = 4;
    pub const YEAR: usize = 5;
    pub const WDAY: usize = 6;
    pub const YDAY: usize = 7;
}

struct Reader<T> {
    begin: usize,
    end: usize,
    err: u32,
    time: *mut i32,
    letters: std::marker::PhantomData<T>,
}

impl<T: Letter> Reader<T> {
    unsafe fn more(&mut self) -> bool {
        let r = stream::at_end::<T>(&mut self.begin) != stream::at_end::<T>(&mut self.end);
        if !r {
            self.err |= EOF;
        }
        r
    }

    unsafe fn blank(&mut self) {
        while self.more() && mask(stream::peek::<T>(self.begin)) & SPACE != 0 {
            stream::skip::<T>(self.begin);
        }
    }

    unsafe fn exact(&mut self, letter: u8) {
        if self.more() && stream::peek::<T>(self.begin) == T::from_byte(letter) {
            stream::skip::<T>(self.begin);
        } else {
            self.err |= FAIL;
        }
    }

    unsafe fn number(&mut self, most: usize) -> Option<i32> {
        let (mut value, mut n) = (0, 0);
        while n < most && self.more() {
            let c = stream::peek::<T>(self.begin).code();
            if !(48..58).contains(&c) {
                break;
            }
            value = value * 10 + c as i32 - 48;
            n += 1;
            stream::skip::<T>(self.begin);
        }
        if n == 0 {
            self.err |= FAIL;
            None
        } else {
            Some(value)
        }
    }

    unsafe fn field(&mut self, k: usize, most: usize, lo: i32, hi: i32, add: i32) {
        if let Some(value) = self.number(most) {
            if value < lo || value > hi {
                self.err |= FAIL;
            } else {
                *self.time.add(k) = value + add;
            }
        }
    }

    unsafe fn word(&mut self, names: &[&str]) -> Option<i32> {
        let mut text = String::new();
        while self.more() {
            let c = lower(stream::peek::<T>(self.begin)).code();
            let Some(letter) = char::from_u32(c).filter(|c| c.is_ascii_alphabetic()) else {
                break;
            };
            text.push(letter);
            if !names.iter().any(|n| n.starts_with(&text)) {
                text.pop();
                break;
            }
            stream::skip::<T>(self.begin);
        }
        let r = names
            .iter()
            .position(|n| *n == text || text.len() == 3 && n.starts_with(&text));
        if r.is_none() {
            self.err |= FAIL;
        }
        r.map(|r| r as i32)
    }

    unsafe fn one(&mut self, letter: u8) {
        match letter {
            b'a' | b'A' => {
                if let Some(d) = self.word(&DAYS) {
                    *self.time.add(tm::WDAY) = d;
                }
            }
            b'b' | b'B' | b'h' => {
                if let Some(m) = self.word(&MONTHS) {
                    *self.time.add(tm::MON) = m;
                }
            }
            b'c' => self.all("%a %b %d %H:%M:%S %Y"),
            b'd' | b'e' => {
                self.blank();
                self.field(tm::DAY, 2, 1, 31, 0)
            }
            b'D' | b'x' => self.all("%m/%d/%y"),
            b'F' => self.all("%Y-%m-%d"),
            b'H' => self.field(tm::HOUR, 2, 0, 23, 0),
            b'I' => self.field(tm::HOUR, 2, 1, 12, 0),
            b'j' => self.field(tm::YDAY, 3, 1, 366, -1),
            b'm' => self.field(tm::MON, 2, 1, 12, -1),
            b'M' => self.field(tm::MIN, 2, 0, 59, 0),
            b'n' | b't' => self.blank(),
            b'r' => self.all("%I:%M:%S %p"),
            b'R' => self.all("%H:%M"),
            b'S' => self.field(tm::SEC, 2, 0, 60, 0),
            b'T' | b'X' => self.all("%H:%M:%S"),
            b'w' => self.field(tm::WDAY, 1, 0, 6, 0),
            b'p' => {
                let h = *self.time.add(tm::HOUR);
                if h > 12 {
                    self.err |= FAIL;
                    return;
                }
                if let Some(word) = self.word(&["am", "pm"]) {
                    *self.time.add(tm::HOUR) = if word == 0 {
                        if h == 12 {
                            0
                        } else {
                            h
                        }
                    } else if h < 12 {
                        h + 12
                    } else {
                        h
                    };
                }
            }
            b'y' => {
                if let Some(value) = self.number(4) {
                    *self.time.add(tm::YEAR) = if value < 69 {
                        value + 100
                    } else if value < 100 {
                        value
                    } else {
                        value - 1900
                    };
                }
            }
            b'Y' => {
                if let Some(v) = self.number(4) {
                    *self.time.add(tm::YEAR) = v - 1900;
                }
            }
            b'%' => self.exact(b'%'),
            _ => self.err |= FAIL,
        }
    }

    unsafe fn all(&mut self, path: &str) {
        let bytes = path.as_bytes();
        let mut i = 0;
        while i < bytes.len() && self.err & FAIL == 0 {
            if bytes[i] == b'%' {
                i += 1;
                self.one(bytes[i]);
            } else if bytes[i] == b' ' {
                self.blank();
            } else {
                self.exact(bytes[i]);
            }
            i += 1;
        }
    }

    unsafe fn done(mut self, err: *mut u32) -> usize {
        self.more();
        *err |= self.err;
        self.begin
    }
}

unsafe fn reader<T: Letter>(b: usize, e: usize, t: *mut i32) -> Reader<T> {
    Reader {
        begin: b,
        end: e,
        err: 0,
        time: t,
        letters: std::marker::PhantomData,
    }
}

unsafe extern "C" fn date_order(_f: usize) -> i32 {
    2
}

macro_rules! readers {
    ($($n:ident $c:literal),*) => {
        $(
            unsafe extern "C" fn $n<T: Letter>(
                _f: usize,
                b: usize,
                e: usize,
                _ios: *mut Ios,
                err: *mut u32,
                t: *mut i32
            ) -> usize {
                let mut r = reader::<T>(b, e, t);
                r.one($c);
                r.done(err)
            }
        )*
    };
}
readers! { get_time_t b'T', get_time_d b'x', get_time_w b'a', get_time_m b'b', get_time_y b'y' }

#[allow(clippy::too_many_arguments)]
unsafe extern "C" fn get_time_f<T: Letter>(
    _f: usize,
    b: usize,
    e: usize,
    _ios: *mut Ios,
    err: *mut u32,
    t: *mut i32,
    form: u8,
    _extra: u8,
) -> usize {
    let mut r = reader::<T>(b, e, t);
    r.one(form);
    r.done(err)
}

#[allow(clippy::too_many_arguments)]
unsafe extern "C" fn get_time_pattern<T: Letter>(
    f: usize,
    mut b: usize,
    mut e: usize,
    ios: *mut Ios,
    err: *mut u32,
    t: *mut i32,
    mut p: *const T,
    pe: *const T,
) -> usize {
    *err = 0;
    while p < pe && *err == 0 {
        if stream::at_end::<T>(&mut b) == stream::at_end::<T>(&mut e) {
            *err = FAIL;
            break;
        }
        let c = *p;
        if c.code() == 37 {
            p = p.add(1);
            if p == pe {
                *err = FAIL;
                break;
            }
            let (mut form, mut extra) = ((*p).code() as u8, 0);
            if form == b'E' || form == b'O' {
                p = p.add(1);
                if p == pe {
                    *err = FAIL;
                    break;
                }
                extra = form;
                form = (*p).code() as u8;
            }
            b = virt!(
                f,
                9,
                (usize, usize, *mut Ios, *mut u32, *mut i32, u8, u8) -> usize,
                b,
                e,
                ios,
                err,
                t,
                form,
                extra
            );
            p = p.add(1);
        } else if mask(c) & SPACE != 0 {
            while p < pe && mask(*p) & SPACE != 0 {
                p = p.add(1);
            }
            let mut r = reader::<T>(b, e, t);
            r.blank();
            b = r.begin;
        } else if lower(stream::peek::<T>(b)) == lower(c) {
            stream::skip::<T>(b);
            p = p.add(1);
        } else {
            *err = FAIL;
        }
    }
    finish::<T>(b, e, err)
}

fn format_of(name: &str) -> Option<(u8, u8, &'static [u8])> {
    let base = name.split(['.', '@']).next().unwrap();
    if matches!(base, "C" | "POSIX") {
        return Some((b'.', b',', b""));
    }
    let bytes = base.as_bytes();
    if bytes.len() != 5
        || bytes[2] != b'_'
        || !bytes[..2].iter().all(|c| c.is_ascii_lowercase())
        || !bytes[3..].iter().all(|c| c.is_ascii_uppercase())
    {
        return None;
    }
    Some(match &base[..2] {
        "en" | "ja" | "ko" | "zh" | "he" | "th" => (b'.', b',', b"\x03\x03"),
        "de" | "es" | "it" | "nl" | "da" | "pt" | "tr" | "id" | "el" => (b',', b'.', b"\x03\x03"),
        "fr" | "ru" | "pl" | "cs" | "sv" | "fi" | "nb" | "no" | "uk" | "hu" | "sk" | "bg" => {
            (b',', b' ', b"\x03\x03")
        }
        _ => (b'.', b',', b"\x03\x03"),
    })
}

unsafe fn with(i: usize, index: usize, f: usize, name: String) -> usize {
    let mut method = copy_of(&*(i as *const Imp), name);
    if method.facets.len() <= index {
        method.facets.resize(index + 1, 0);
    }
    let old = std::mem::replace(&mut method.facets[index], f);
    (*((f + 8) as *const AtomicI64)).fetch_add(1, Relaxed);
    if old != 0 {
        facet_release(old);
    }
    Box::into_raw(Box::new(method)) as usize
}

symbols! { list;
    "_ZNSt3__16locale5facetD1Ev" | "_ZNSt3__16locale5facetD2Ev"
    fn facet_end(_f: usize) {}

    "_ZNSt3__16locale5facetD0Ev"
    fn facet_del(f: usize) {
        delete(f)
    }

    "_ZNSt3__16locale5facet16__on_zero_sharedEv"
    fn facet_zero(f: usize) {
        virt!(f, 1, () -> ())
    }

    "_ZNSt3__16locale2id5__getEv"
    fn id_get(i: *mut FacetId) -> i64 {
        static L: std::sync::Mutex<()> = std::sync::Mutex::new(());
        if std::ptr::read_volatile(&raw const (*i).ready) != u64::MAX {
            let _l = L.lock().unwrap();
            if (*i).ready != u64::MAX {
                (*i).number.store(NEXT.fetch_add(1, Relaxed) + 1, Relaxed);
                std::sync::atomic::fence(Release);
                std::ptr::write_volatile(&raw mut (*i).ready, u64::MAX);
            }
        }
        (*i).number.load(Acquire) as i64 - 1
    }

    "_ZNSt3__16locale7classicEv"
    fn classic() -> usize {
        CLASSIC.pointer() as usize
    }

    "_ZNSt3__16localeC1Ev" | "_ZNSt3__16localeC2Ev"
    fn new(l: *mut usize) {
        *l = current();
    }

    "_ZNSt3__16localeC1ERKS0_" | "_ZNSt3__16localeC2ERKS0_"
    fn copy(l: *mut usize, o: *const usize) {
        *l = hold(*o);
    }

    "_ZNSt3__16localeC1EPKc" | "_ZNSt3__16localeC2EPKc"
    fn named(l: *mut usize, n: *const u8) {
        if n.is_null() {
            throw_runtime_error("locale constructed with null")
        }
        let text = astr(n);
        let real = if text.is_empty() {
            ["LC_ALL", "LC_NUMERIC", "LANG"]
                .iter()
                .find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty()))
                .filter(|v| format_of(v).is_some())
                .unwrap_or("C".into())
        } else {
            text.clone()
        };
        let Some((p, t, bytes)) = format_of(&real) else {
            drop(real);
            throw_runtime_error(&format!(
                "collate_byname<char>::collate_byname failed to construct for {text}"
            ))
        };
        if real == "C" {
            *l = classic_imp();
            return;
        }
        let mut i = classic_imp();
        let old = i;
        for k in [0, 1] {
            let f = super::new(48);
            if k == 0 {
                numpunct_new::<u8>(f, 0);
                numpunct_fill::<u8>(f, p, t, bytes);
            } else {
                numpunct_new::<i32>(f, 0);
                numpunct_fill::<i32>(f, p, t, bytes);
            }
            let next = with(i, nr::NUMPUNCT + k, f, real.clone());
            if i != old {
                let_go(i);
            }
            i = next;
        }
        if real != "POSIX" {
            let f = super::new(48);
            write_at(f, first(&VT_CV_W));
            write_at(f + 8, -1i64);
            write_at(f + 16, 1usize);
            let next = with(i, nr::CODECVT + 1, f, real.clone());
            let_go(i);
            i = next;
        }
        *l = i;
    }

    "_ZNSt3__16localeC1ERKNS_12basic_stringIcNS_11char_traitsIcEENS_9allocatorIcEEEE"
    | "_ZNSt3__16localeC2ERKNS_12basic_stringIcNS_11char_traitsIcEENS_9allocatorIcEEEE"
    fn named_s(l: *mut usize, n: *const Str<u8>) {
        named(l, (*n).data())
    }

    "_ZNSt3__16localeD1Ev" | "_ZNSt3__16localeD2Ev"
    fn end(l: *const usize) {
        let_go(*l)
    }

    "_ZNSt3__16localeaSERKS0_"
    fn assign(l: *mut usize, o: *const usize) -> *mut usize {
        let new = hold(*o);
        let_go(*l);
        *l = new;
        l
    }

    "_ZNSt3__16locale6globalERKS0_"
    fn global(r: *mut usize, l: *const usize) -> *mut usize {
        *r = hold(GLOBAL.swap(hold(*l), AcqRel));
        r
    }

    "_ZNKSt3__16locale4nameEv"
    fn name_of(r: *mut Str<u8>, l: usize) -> *mut Str<u8> {
        put(r, &imp(l).name)
    }

    "_ZNKSt3__16localeeqERKS0_"
    fn equal(l: usize, o: usize) -> bool {
        read_at::<usize>(l) == read_at::<usize>(o) || imp(l).name != "*" && imp(l).name == imp(o).name
    }

    "_ZNKSt3__16locale9has_facetERNS0_2idE"
    fn has(l: usize, i: *mut FacetId) -> bool {
        let k = id_get(i) as usize;
        imp(l).facets.get(k).is_some_and(|f| *f != 0)
    }

    "_ZNKSt3__16locale9use_facetERNS0_2idE"
    fn use_facet(l: usize, i: *mut FacetId) -> usize {
        let k = id_get(i) as usize;
        facet(read_at(l), k)
    }

    "_ZNSt3__16locale14__install_ctorERKS0_PNS0_5facetEl"
    fn install(l: *mut usize, o: *const usize, f: usize, k: i64) {
        *l = if f != 0 {
            with(*o, k as usize, f, "*".into())
        } else {
            hold(*o)
        };
    }

    "_ZNSt3__15ctypeIcE13classic_tableEv"
    fn classic_table() -> usize {
        &raw const TABLE as usize
    }

    "_ZNSt3__15ctypeIcEC1EPKjbm" | "_ZNSt3__15ctypeIcEC2EPKjbm"
    fn ctype_new(f: usize, t: usize, del: bool, refs: usize) {
        write_at(f, first(&VT_CTYPE_C));
        write_at(f + 8, refs as i64 - 1);
        write_at(f + 16, if t == 0 { classic_table() } else { t });
        write_at(f + 24, del);
    }

    "_ZNSt3__15ctypeIcED1Ev" | "_ZNSt3__15ctypeIcED2Ev"
    fn ctype_done(f: usize) {
        ctype_end(f)
    }

    "_ZNSt3__17codecvtIwc11__mbstate_tEC1Em" | "_ZNSt3__17codecvtIwc11__mbstate_tEC2Em"
    fn codecvt_new(f: usize, refs: usize) {
        write_at(f, first(&VT_CV_W));
        write_at(f + 8, refs as i64 - 1);
        write_at(f + 16, 0usize);
    }

    "_ZNSt3__17codecvtIwc11__mbstate_tED1Ev" | "_ZNSt3__17codecvtIwc11__mbstate_tED2Ev"
    fn codecvt_end(_f: usize) {}
}
