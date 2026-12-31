use crate::order::*;
use std::collections::HashMap;
use std::ffi::CStr;
use std::sync::atomic::AtomicPtr;

use super::{Pointer, Shared};
use crate::util::*;

pub type TypeInfo = usize;

unsafe extern "C" fn nothing(_o: usize) {}

unsafe extern "C" fn can_catch(me: TypeInfo, t: TypeInfo, at: *mut usize) -> bool {
    catches(me, t, at)
}

type VTable = Shared<[Pointer; 7]>;

const fn vtable_for(pointer: Pointer) -> VTable {
    Shared([
        std::ptr::null(),
        pointer,
        nothing as Pointer,
        nothing as Pointer,
        nothing as Pointer,
        nothing as Pointer,
        can_catch as Pointer,
    ])
}

pub const fn first<const N: usize>(v: &'static Shared<[Pointer; N]>) -> Pointer {
    (&raw const v.0 as *const Pointer).wrapping_add(2) as Pointer
}

pub static VT_FUNDAMENTAL: VTable = vtable_for(&raw const TI_FUNDAMENTAL as Pointer);
pub static VT_CLASS: VTable = vtable_for(&raw const TI_CLASS as Pointer);
pub static VT_SI: VTable = vtable_for(&raw const TI_SI as Pointer);
pub static VT_VMI: VTable = vtable_for(&raw const TI_VMI as Pointer);
pub static VT_POINTER: VTable = vtable_for(&raw const TI_POINTER as Pointer);
pub static VT_FUNCTION: VTable = vtable_for(&raw const TI_FUNCTION as Pointer);
pub static VT_ARRAY: VTable = vtable_for(&raw const TI_ARRAY as Pointer);
pub static VT_ENUM: VTable = vtable_for(&raw const TI_ENUM as Pointer);
pub static VT_MEMBER: VTable = vtable_for(&raw const TI_MEMBER as Pointer);

pub static VT_OBJC: VTable = vtable_for(std::ptr::null());

pub type Class = Shared<[Pointer; 2]>;
pub type Single = Shared<[Pointer; 3]>;

pub const fn class(name: &'static CStr) -> Class {
    Shared([first(&VT_CLASS), name.as_ptr() as Pointer])
}

pub const fn single(name: &'static CStr, base: Pointer) -> Single {
    Shared([first(&VT_SI), name.as_ptr() as Pointer, base])
}

pub const fn multi<const N: usize>(
    name: &'static CStr,
    flags: usize,
    bases: [Pointer; N],
) -> Shared<([Pointer; 3], [Pointer; N])> {
    Shared((
        [first(&VT_VMI), name.as_ptr() as Pointer, flags as Pointer],
        bases,
    ))
}

static TI_INFO: Class = class(c"St9type_info");
static TI_SHIM: Single = single(
    c"N10__cxxabiv116__shim_type_infoE",
    &raw const TI_INFO as Pointer,
);
static TI_CLASS: Single = single(
    c"N10__cxxabiv117__class_type_infoE",
    &raw const TI_SHIM as Pointer,
);

static TI_FUNDAMENTAL: Single = single(
    c"N10__cxxabiv123__fundamental_type_infoE",
    &raw const TI_SHIM as Pointer,
);

static TI_SI: Single = single(
    c"N10__cxxabiv120__si_class_type_infoE",
    &raw const TI_CLASS as Pointer,
);

static TI_VMI: Single = single(
    c"N10__cxxabiv121__vmi_class_type_infoE",
    &raw const TI_CLASS as Pointer,
);

static TI_PBASE: Single = single(
    c"N10__cxxabiv117__pbase_type_infoE",
    &raw const TI_SHIM as Pointer,
);

static TI_POINTER: Single = single(
    c"N10__cxxabiv119__pointer_type_infoE",
    &raw const TI_PBASE as Pointer,
);

static TI_MEMBER: Single = single(
    c"N10__cxxabiv129__pointer_to_member_type_infoE",
    &raw const TI_PBASE as Pointer,
);

static TI_FUNCTION: Single = single(
    c"N10__cxxabiv120__function_type_infoE",
    &raw const TI_SHIM as Pointer,
);

static TI_ARRAY: Single = single(
    c"N10__cxxabiv117__array_type_infoE",
    &raw const TI_SHIM as Pointer,
);

static TI_ENUM: Single = single(
    c"N10__cxxabiv116__enum_type_infoE",
    &raw const TI_SHIM as Pointer,
);

macro_rules! basic {
    ($($c:literal $n:ident $p:ident $k:ident),*) => {
        $(
            pub static $n: Class = Shared([first(&VT_FUNDAMENTAL), concat!($c, "\0").as_ptr() as Pointer]);
            static $p: Shared<[Pointer; 4]> = Shared([
                first(&VT_POINTER),
                concat!("P", $c, "\0").as_ptr() as Pointer,
                std::ptr::null(),
                &raw const $n as Pointer
            ]);

            static $k: Shared<[Pointer; 4]> = Shared([
                first(&VT_POINTER),
                concat!("PK", $c, "\0").as_ptr() as Pointer,
                1usize as Pointer,
                &raw const $n as Pointer
            ]);
        )*

        fn basics(v: &mut HashMap<&'static str, usize>) {
            $(
                for (n, t) in [
                    (concat!("_ZTI", $c), &raw const $n as usize),
                    (concat!("_ZTIP", $c), &raw const $p as usize),
                    (concat!("_ZTIPK", $c), &raw const $k as usize)
                ] {
                    v.insert(n, t);
                }
                for (n, s) in [
                    (concat!("_ZTS", $c), &$n.0[1]),
                    (concat!("_ZTSP", $c), &$p.0[1]),
                    (concat!("_ZTSPK", $c), &$k.0[1])
                ] {
                    v.insert(n, *s as usize);
                }
            )*
        }
    };
}
basic! {
    "v" T_V P_V K_V,
    "Dn" T_DN P_DN K_DN,
    "b" T_B P_B K_B,
    "w" T_W P_W K_W,
    "c" T_C P_C K_C,
    "a" T_A P_A K_A,
    "h" T_H P_H K_H,
    "s" T_S P_S K_S,
    "t" T_T P_T K_T,
    "i" T_I P_I K_I,
    "j" T_J P_J K_J,
    "l" T_L P_L K_L,
    "m" T_M P_M K_M,
    "x" T_X P_X K_X,
    "y" T_Y P_Y K_Y,
    "n" T_N P_N K_N,
    "o" T_O P_O K_O,
    "f" T_F P_F K_F,
    "d" T_D P_D K_D,
    "e" T_E P_E K_E,
    "Du" T_DU P_DU K_DU,
    "Ds" T_DS P_DS K_DS,
    "Di" T_DI P_DI K_DI
}

pub fn list(map: &mut HashMap<&'static str, usize>) {
    basics(map);
    functions(map);
    for (name, shared) in [
        (
            "_ZTVN10__cxxabiv123__fundamental_type_infoE",
            &VT_FUNDAMENTAL,
        ),
        ("_ZTVN10__cxxabiv117__class_type_infoE", &VT_CLASS),
        ("_ZTVN10__cxxabiv120__si_class_type_infoE", &VT_SI),
        ("_ZTVN10__cxxabiv121__vmi_class_type_infoE", &VT_VMI),
        ("_ZTVN10__cxxabiv119__pointer_type_infoE", &VT_POINTER),
        (
            "_ZTVN10__cxxabiv129__pointer_to_member_type_infoE",
            &VT_MEMBER,
        ),
        ("_ZTVN10__cxxabiv120__function_type_infoE", &VT_FUNCTION),
        ("_ZTVN10__cxxabiv117__array_type_infoE", &VT_ARRAY),
        ("_ZTVN10__cxxabiv116__enum_type_infoE", &VT_ENUM),
        ("objc_ehtype_vtable", &VT_OBJC),
    ] {
        map.insert(name, shared as *const VTable as usize);
    }
    map.insert("_ZTISt9type_info", &raw const TI_INFO as usize);
}

fn has_kind(kind: usize, v: &'static VTable) -> bool {
    kind == first(v) as usize
}

pub unsafe fn name_address(type_info: TypeInfo) -> usize {
    const NOT_UNIQUE: usize = 1 << 63;
    read_at::<usize>(type_info + 8) & !NOT_UNIQUE
}

pub unsafe fn same(type_info: TypeInfo, b: TypeInfo) -> bool {
    if type_info == b {
        return true;
    }
    if type_info == 0 || b == 0 {
        return false;
    }
    let (x, y) = (name_address(type_info), name_address(b));
    x == y || CStr::from_ptr(x as *const _) == CStr::from_ptr(y as *const _)
}

unsafe fn walk(
    type_info: TypeInfo,
    at: usize,
    public: bool,
    f: &mut dyn FnMut(TypeInfo, usize, bool),
) {
    f(type_info, at, public);
    let k: usize = read_at(type_info);
    if has_kind(k, &VT_SI) {
        walk(read_at(type_info + 16), at, public, f);
    } else if has_kind(k, &VT_VMI) {
        for i in 0..read_at::<u32>(type_info + 20) as usize {
            let (b, o): (usize, isize) = (
                read_at(type_info + 24 + i * 16),
                read_at(type_info + 32 + i * 16),
            );
            let off = if at == 0 {
                0
            } else if o & 1 != 0 {
                read_at::<isize>((read_at::<usize>(at) as isize + (o >> 8)) as usize)
            } else {
                o >> 8
            };
            walk(b, at.wrapping_add_signed(off), public && o & 2 != 0, f);
        }
    }
}

unsafe fn places(type_info: TypeInfo, at: usize, want: TypeInfo) -> Vec<(usize, bool)> {
    let mut list: Vec<(usize, bool)> = vec![];
    walk(type_info, at, true, &mut |object, a, public| {
        if same(object, want) {
            match list.iter_mut().find(|f| f.0 == a) {
                Some(f) => f.1 |= public,
                None => list.push((a, public)),
            }
        }
    });
    list
}

unsafe fn base(type_info: TypeInfo, at: usize, want: TypeInfo) -> Option<usize> {
    match places(type_info, at, want)[..] {
        [(a, true)] => Some(a),
        _ => None,
    }
}

pub unsafe fn catches(type_info: TypeInfo, object: TypeInfo, at: *mut usize) -> bool {
    let (ck, tk): (usize, usize) = (read_at(type_info), read_at(object));
    let class = |k| has_kind(k, &VT_CLASS) || has_kind(k, &VT_SI) || has_kind(k, &VT_VMI);
    if has_kind(ck, &VT_OBJC) {
        return super::except::objc_catches(type_info, object, at);
    }
    if has_kind(tk, &VT_OBJC) {
        return false;
    }
    if has_kind(ck, &VT_POINTER)
        && (has_kind(tk, &VT_POINTER)
            || has_kind(tk, &VT_FUNDAMENTAL) && same(object, &raw const T_DN as usize))
    {
        let v: usize = if has_kind(tk, &VT_POINTER) {
            read_at(*at)
        } else {
            *at = 0;
            return true;
        };
        if same(type_info, object) {
            *at = v;
            return true;
        }
        let (mut a, mut b, mut deep) = (type_info, object, false);

        loop {
            let (fa, fb): (u32, u32) = (read_at(a + 16), read_at(b + 16));
            if fb & !fa & 7 != 0 || fa & !fb & 0x60 != 0 {
                return false;
            }
            (a, b) = (read_at(a + 24), read_at(b + 24));
            if same(a, b) {
                *at = v;
                return true;
            }
            if !deep {
                if same(a, &raw const T_V as usize) {
                    *at = v;
                    return !has_kind(read_at(b), &VT_FUNCTION);
                }
                if class(read_at(a)) && class(read_at(b)) {
                    return base(b, v, a).is_some_and(|p| {
                        *at = p;
                        true
                    });
                }
            } else if fa & 1 == 0 {
                return false;
            }
            if !has_kind(read_at(a), &VT_POINTER)
                || !has_kind(read_at(b), &VT_POINTER)
                || fa & 1 == 0
            {
                return false;
            }
            deep = true;
        }
    }
    if has_kind(ck, &VT_MEMBER)
        && has_kind(tk, &VT_FUNDAMENTAL)
        && same(object, &raw const T_DN as usize)
    {
        static NONE: [usize; 2] = [0; 2];
        static NO_FIELD: isize = -1;
        *at = if has_kind(read_at(read_at::<usize>(type_info + 24)), &VT_FUNCTION) {
            NONE.as_ptr() as usize
        } else {
            &raw const NO_FIELD as usize
        };
        return true;
    }
    if has_kind(ck, &VT_MEMBER) && has_kind(tk, &VT_MEMBER) {
        let (fa, fb): (u32, u32) = (read_at(type_info + 16), read_at(object + 16));
        return fb & !fa & 7 == 0
            && fa & !fb & 0x60 == 0
            && same(read_at(type_info + 24), read_at(object + 24))
            && same(read_at(type_info + 32), read_at(object + 32));
    }
    if same(type_info, object) {
        return true;
    }
    class(ck)
        && class(tk)
        && base(object, *at, type_info).is_some_and(|p| {
            *at = p;
            true
        })
}

struct Answer {
    vtable: usize,
    src: TypeInfo,
    dst: TypeInfo,
    off: isize,
    next: *mut Answer,
}

const NONE: isize = isize::MIN;

static ANSWERS: [AtomicPtr<Answer>; 2048] = [const { AtomicPtr::new(std::ptr::null_mut()) }; 2048];

#[cold]
unsafe fn work_out(p: usize, src: TypeInfo, dst: TypeInfo) -> isize {
    let vt: usize = read_at(p);
    let whole = p.wrapping_add_signed(read_at::<isize>(vt - 16));
    let type_info: TypeInfo = read_at(vt - 8);
    let found = places(type_info, whole, dst);
    let mut from_here = false;
    walk(type_info, whole, true, &mut |b, a, public| {
        from_here |= a == p && public && same(b, src)
    });

    let mut down = found.iter().filter(|f| {
        let mut has = false;
        walk(dst, f.0, true, &mut |b, a, public| {
            has |= a == p && public && same(b, src)
        });
        has
    });
    let r = match (down.next(), down.next()) {
        (Some(f), None) => Some(f.0),
        (Some(_), Some(_)) => None,
        _ => {
            if from_here && found.len() == 1 && found[0].1 {
                Some(found[0].0)
            } else {
                None
            }
        }
    };
    r.map_or(NONE, |r| r as isize - p as isize)
}

symbols! { functions;
    "__dynamic_cast"
    fn dynamic_cast(p: usize, src: TypeInfo, dst: TypeInfo, _hint: isize) -> usize {
        if p == 0 {
            return 0;
        }
        let vt: usize = read_at(p);
        let slot = &ANSWERS[((vt >> 3) ^ (dst >> 4).wrapping_mul(0x9e37_79b1) ^ (src >> 5)) & 2047];
        let head = slot.load(Acquire);
        let mut answer = head;
        while let Some(x) = answer.as_ref() {
            if x.vtable == vt && x.dst == dst && x.src == src {
                return if x.off == NONE {
                    0
                } else {
                    p.wrapping_add_signed(x.off)
                };
            }
            answer = x.next;
        }
        let off = work_out(p, src, dst);
        let n = Box::into_raw(Box::new(Answer {
            vtable: vt,
            src,
            dst,
            off,
            next: head,
        }));
        if slot.compare_exchange(head, n, Release, Relaxed).is_err() {
            drop(Box::from_raw(n));
        }
        if off == NONE {
            0
        } else {
            p.wrapping_add_signed(off)
        }
    }

    "_ZNSt9type_infoD1Ev" | "_ZNSt9type_infoD2Ev"
    fn type_info_end(_t: usize) {}
}
