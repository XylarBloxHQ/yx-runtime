use std::any::TypeId;
use std::arch::naked_asm;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ffi::CString;
use std::sync::atomic::Ordering::*;
use std::sync::atomic::{fence, AtomicI64, AtomicU32, AtomicUsize};
use std::sync::{Condvar, Mutex, OnceLock, RwLock};

use crate::sys;
use crate::util::*;

pub type Id = usize;
pub type Sel = usize;
pub type Class = usize;
pub type Imp = usize;

pub struct Method {
    pub sel: &'static str,
    pub enc: &'static str,
    pub imp: Imp,
}

#[macro_export]
macro_rules! classes {
    (@ - $i:ident $c:ident) => {
        $i
    };
    (@ + $i:ident $c:ident) => {
        $c
    };
    (
        $(
            class $n:ident : $s:ident [$iv:ty] {
                $(
                    $k:tt $sel:literal $enc:literal fn(
                        $($a:ident: $t:ty),* $(,)?
                    ) $(-> $r:ty)? $b:block
                )*
            }
        )*
    ) => {
        #[allow(unused_mut, clippy::vec_init_then_push)]
        pub fn register() {
            $({
                let mut inst: Vec<$crate::mac::objc::Method> = vec![];
                let mut class: Vec<$crate::mac::objc::Method> = vec![];
                $({
                    #[allow(unused_variables, clippy::too_many_arguments)]
                    unsafe extern "C" fn f($($a: $t),*) $(-> $r)? $b
                    $crate::classes!(@ $k inst class).push($crate::mac::objc::Method {
                        sel: $sel,
                        enc: $enc,
                        imp: f as *const () as usize
                    });
                })*
                $crate::mac::objc::define::<$iv>(stringify!($n), stringify!($s), inst, class);
            })*
        }
    };
}

#[macro_export]
macro_rules! extend {
    (
        $f:ident,
        $(
            $n:ident {
                $(
                    $k:tt $sel:literal $enc:literal fn(
                        $($a:ident: $t:ty),* $(,)?
                    ) $(-> $r:ty)? $b:block
                )*
            }
        )*
    ) => {
        #[allow(unused_mut, clippy::vec_init_then_push)]
        pub fn $f() {
            $({
                let mut inst: Vec<$crate::mac::objc::Method> = vec![];
                let mut class: Vec<$crate::mac::objc::Method> = vec![];
                $({
                    #[allow(unused_variables, clippy::too_many_arguments)]
                    unsafe extern "C" fn f($($a: $t),*) $(-> $r)? $b
                    $crate::classes!(@ $k inst class).push($crate::mac::objc::Method {
                        sel: $sel,
                        enc: $enc,
                        imp: f as *const () as usize
                    });
                })*
                $crate::mac::objc::add_methods(stringify!($n), inst, class);
            })*
        }
    };
}

#[macro_export]
macro_rules! msg {
    ($o:expr, $s:literal, ($($t:ty),*) -> $r:ty $(, $a:expr)*) => {{
        static S: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        let s = $crate::mac::objc::cached_sel(&S, $s);
        let o: $crate::mac::objc::Id = $o;
        if o == 0 {
            std::mem::zeroed::<$r>()
        } else {
            let f = if std::mem::size_of::<$r>() > 16 {
                $crate::mac::objc::objc_msgSend_stret as *const ()
            } else {
                $crate::mac::objc::objc_msgSend as *const ()
            };
            std::mem::transmute::<*const (), unsafe extern "C" fn(
                $crate::mac::objc::Id,
                $crate::mac::objc::Sel $(, $t)*
            ) -> $r>(f)(o, s $(, $a)*)
        }
    }};
}

pub fn sel(name: &str) -> Sel {
    static T: OnceLock<RwLock<HashMap<&'static str, usize>>> = OnceLock::new();
    let lock = T.get_or_init(Default::default);
    if let Some(s) = lock.read().unwrap().get(name) {
        return *s;
    }
    let mut t = lock.write().unwrap();
    if let Some(s) = t.get(name) {
        return *s;
    }

    let p = unsafe { sys::calloc(1, name.len() + 1) as *mut u8 };
    unsafe {
        std::ptr::copy_nonoverlapping(name.as_ptr(), p, name.len());
        t.insert(
            std::str::from_utf8_unchecked(std::slice::from_raw_parts(p, name.len())),
            p as usize,
        );
    }
    p as usize
}

pub fn cached_sel(atomic: &AtomicUsize, name: &str) -> Sel {
    let s = atomic.load(Relaxed);
    if s != 0 {
        return s;
    }
    let s = sel(name);
    atomic.store(s, Relaxed);
    s
}

pub fn sel_name(s: Sel) -> String {
    unsafe { astr(s as *const u8) }
}

#[repr(C)]
struct Cls {
    isa: usize,
    sup: usize,
    cache: AtomicUsize,
    vtable: usize,
    runtime: usize,
}

struct Part {
    tid: TypeId,
    off: usize,
    init: unsafe fn(usize),
    drop: unsafe fn(usize),
}

impl Clone for Part {
    fn clone(&self) -> Self {
        Part { ..*self }
    }
}

pub struct Runtime {
    pub name: &'static str,
    pub size: usize,
    meta: bool,
    other: usize,
    custom: AtomicU32,
    headless: bool,
    system: bool,
    methods: Mutex<HashMap<Sel, (Imp, usize)>>,
    parts: Vec<Part>,
    cxx: Vec<(Imp, Imp)>,
    protocols: Mutex<Vec<String>>,
    state: Mutex<(u8, u32)>,
    wake: Condvar,
    placeholder: bool,
}

unsafe fn cls(c: Class) -> &'static Cls {
    &*(c as *const Cls)
}

pub unsafe fn runtime_of(c: Class) -> &'static Runtime {
    &*(cls(c).runtime as *const Runtime)
}

pub unsafe fn isa(o: Id) -> Class {
    read_at(o)
}

pub unsafe fn superclass(c: Class) -> Class {
    cls(c).sup
}

pub unsafe fn is_class(o: Id) -> bool {
    o != 0 && runtime_of(isa(o)).meta
}

static NAMES: Mutex<Option<HashMap<&'static str, Class>>> = Mutex::new(None);

pub fn class_named(name: &str) -> Option<Class> {
    NAMES
        .lock()
        .unwrap()
        .get_or_insert_default()
        .get(name)
        .copied()
        .filter(|c| unsafe { !runtime_of(*c).placeholder })
}

pub fn class(name: &str) -> Class {
    if let Some(c) = NAMES.lock().unwrap().get_or_insert_default().get(name) {
        return *c;
    }
    unsafe { make(name, 0, 8, vec![], vec![], vec![], true) }
}

pub fn symbol(name: &str) -> Option<usize> {
    if name == "__CFConstantStringClassReference" {
        return Some(class("__NSCFConstantString"));
    }
    for (text, c) in [
        ("_NSConcreteStackBlock", "__NSStackBlock__"),
        ("_NSConcreteGlobalBlock", "__NSGlobalBlock__"),
        ("_NSConcreteMallocBlock", "__NSMallocBlock__"),
    ] {
        if name == text {
            return Some(class(c));
        }
    }
    if let Some(c) = name.strip_prefix("OBJC_CLASS_$_") {
        return class_named(c);
    }
    name.strip_prefix("OBJC_METACLASS_$_")
        .and_then(class_named)
        .map(|c| unsafe { isa(c) })
}

pub fn missing_class(name: &str) -> Option<usize> {
    let (meta, c) = match name.strip_prefix("OBJC_CLASS_$_") {
        Some(c) => (false, c),
        None => (true, name.strip_prefix("OBJC_METACLASS_$_")?),
    };
    eprintln!("yx: the class {c} is not written yet");
    define::<()>(
        Box::leak(c.to_string().into_boxed_str()),
        "NSObject",
        vec![],
        vec![],
    );
    let c = class(c);
    Some(if meta { unsafe { isa(c) } } else { c })
}

fn new_cache(class: Class, count: usize) -> usize {
    unsafe {
        let p = sys::calloc(2 + (count + count / 2 + 1) * 2, 8) as usize;
        write_at(p, count - 1);
        write_at(p + 8, class);
        p
    }
}

fn table(methods: Vec<Method>) -> HashMap<Sel, (Imp, usize)> {
    methods
        .into_iter()
        .map(|method| {
            (
                sel(method.sel),
                (
                    method.imp,
                    CString::new(method.enc).unwrap().into_raw() as usize,
                ),
            )
        })
        .collect()
}

unsafe fn make(
    n: &str,
    sup: Class,
    size: usize,
    parts: Vec<Part>,
    inst: Vec<Method>,
    class: Vec<Method>,
    placeholder: bool,
) -> Class {
    let old = NAMES
        .lock()
        .unwrap()
        .get_or_insert_default()
        .get(n)
        .copied();
    let name: &'static str = Box::leak(n.to_string().into_boxed_str());
    let c = old.unwrap_or_else(|| {
        Box::leak(Box::new(
            [const {
                Cls {
                    isa: 0,
                    sup: 0,
                    cache: AtomicUsize::new(0),
                    vtable: 0,
                    runtime: 0,
                }
            }; 2],
        ))
        .as_ptr() as usize
    });
    let m = c + 40;
    let headless = [
        "__NSCFConstantString",
        "__NSStackBlock__",
        "__NSGlobalBlock__",
        "__NSMallocBlock__",
    ]
    .contains(&n)
        || n.starts_with("NSConstant");
    let new = |meta: bool, methods| {
        Box::leak(Box::new(Runtime {
            name,
            size: if meta { 40 } else { size },
            meta,
            other: if meta { c } else { m },
            custom: AtomicU32::new(0),
            headless: headless || meta,
            system: true,
            methods: Mutex::new(methods),
            parts: if meta { vec![] } else { parts.clone() },
            cxx: vec![],
            protocols: Default::default(),
            state: Mutex::new((0, 0)),
            wake: Condvar::new(),
            placeholder,
        })) as *const Runtime as usize
    };
    let (a, b) = (new(false, table(inst)), new(true, table(class)));

    write_at(c, m);
    write_at(c + 8, sup);
    write_at(m, if sup == 0 { m } else { isa(isa(sup)) });
    write_at(m + 8, if sup == 0 { c } else { isa(sup) });
    write_at(c + 32, a);
    write_at(m + 32, b);
    cls(c).cache.store(new_cache(c, 4), Release);
    cls(m).cache.store(new_cache(m, 4), Release);
    NAMES
        .lock()
        .unwrap()
        .get_or_insert_default()
        .insert(name, c);
    set_custom(c);
    set_custom(m);
    c
}

pub fn define<T: Default + 'static>(
    name: &'static str,
    sup: &str,
    inst: Vec<Method>,
    class: Vec<Method>,
) {
    unsafe fn init<T: Default>(p: usize) {
        std::ptr::write(p as *mut T, T::default())
    }

    unsafe fn drop<T>(p: usize) {
        std::ptr::drop_in_place(p as *mut T)
    }
    assert!(std::mem::align_of::<T>() <= 16);
    let s = if name == "NSObject" {
        0
    } else {
        class_named(sup).unwrap_or_else(|| panic!("{name}: its parent {sup} must be defined first"))
    };
    unsafe {
        let (mut size, mut parts) = if s == 0 {
            (8, vec![])
        } else {
            (runtime_of(s).size, runtime_of(s).parts.clone())
        };
        if std::mem::size_of::<T>() > 0 {
            let off = (size + 15) & !15;
            size = off + std::mem::size_of::<T>();
            parts.push(Part {
                tid: TypeId::of::<T>(),
                off,
                init: init::<T>,
                drop: drop::<T>,
            });
        }
        make(name, s, size, parts, inst, class, false);
    }
}

pub fn add_methods(name: &str, inst: Vec<Method>, class: Vec<Method>) {
    let object =
        class_named(name).unwrap_or_else(|| panic!("{name} must be defined before it is extended"));
    unsafe {
        for (c, m) in [(object, inst), (isa(object), class)] {
            runtime_of(c).methods.lock().unwrap().extend(table(m));
            set_custom(c);
        }
    }
    forget_caches();
}

pub fn adopt(name: &str, parts: &[&str]) {
    if let Some(c) = class_named(name) {
        unsafe {
            runtime_of(c)
                .protocols
                .lock()
                .unwrap()
                .extend(parts.iter().map(|s| s.to_string()));
        }
    }
}

unsafe fn set_custom(class: Class) {
    let runtime = runtime_of(class);
    let up = superclass(class);
    let own = {
        let methods = runtime.methods.lock().unwrap();
        ["retain", "release", "autorelease"]
            .iter()
            .any(|n| methods.contains_key(&sel(n)))
    };
    if runtime.name != "NSObject"
        && (runtime.meta || own || up != 0 && runtime_of(up).custom.load(Relaxed) != 0)
        || runtime.meta
    {
        runtime.custom.store(1, Relaxed);
    }
}

fn forget_caches() {
    let names: Vec<Class> = NAMES
        .lock()
        .unwrap()
        .get_or_insert_default()
        .values()
        .copied()
        .collect();
    let _g = FILL.lock().unwrap();
    for object in names {
        unsafe {
            for c in [object, isa(object)] {
                cls(c).cache.store(new_cache(c, 4), Release);
            }
        }
    }
}

pub unsafe fn try_ivars<T: 'static>(object: Id) -> Option<&'static T> {
    if object == 0 {
        return None;
    }
    let type_id = TypeId::of::<T>();
    runtime_of(isa(object))
        .parts
        .iter()
        .find(|p| p.tid == type_id)
        .map(|p| &*((object + p.off) as *const T))
}

#[track_caller]
pub unsafe fn ivars<T: 'static>(object: Id) -> &'static T {
    match try_ivars(object) {
        Some(v) => v,
        None => panic!(
            "{} has no {}",
            if object == 0 {
                "nil"
            } else {
                runtime_of(isa(object)).name
            },
            std::any::type_name::<T>()
        ),
    }
}

pub unsafe fn method(class: Class, selector: Sel) -> Option<Imp> {
    let mut k = class;
    while k != 0 {
        if let Some(m) = runtime_of(k).methods.lock().unwrap().get(&selector) {
            return Some(m.0);
        }
        k = superclass(k);
    }
    None
}

pub unsafe fn encoding(class: Class, selector: Sel) -> Option<String> {
    let mut k = class;
    while k != 0 {
        if let Some(m) = runtime_of(k).methods.lock().unwrap().get(&selector) {
            return Some(astr(m.1 as *const u8));
        }
        k = superclass(k);
    }
    None
}

pub unsafe fn set_method(class: Class, selector: Sel, imp: Imp, enc: usize) -> Option<Imp> {
    let methods = runtime_of(class)
        .methods
        .lock()
        .unwrap()
        .insert(selector, (imp, enc));
    set_custom(class);
    forget_caches();
    methods.map(|o| o.0)
}

pub unsafe fn kind_of(mut class: Class, k: Class) -> bool {
    while class != 0 {
        if class == k {
            return true;
        }
        class = superclass(class);
    }
    false
}

pub unsafe fn is_kind(o: Id, n: &str) -> bool {
    o != 0 && class_named(n).is_some_and(|k| kind_of(isa(o), k))
}

pub unsafe fn responds(o: Id, s: &str) -> bool {
    o != 0 && method(isa(o), sel(s)).is_some()
}

unsafe fn initialize(class: Class) -> bool {
    let runtime = runtime_of(class);
    let object = if runtime.meta { runtime.other } else { class };
    let r = runtime_of(object);
    let me = sys::gettid();
    {
        let mut state = r.state.lock().unwrap();
        loop {
            match state.0 {
                2 => return true,
                1 if state.1 == me => return false,
                1 => state = r.wake.wait(state).unwrap(),
                _ => {
                    *state = (1, me);
                    break;
                }
            }
        }
    }
    let up = superclass(object);
    if up != 0 {
        initialize(up);
    }
    let i = sel("initialize");
    if let Some(f) = method(isa(object), i) {
        std::mem::transmute::<usize, unsafe extern "C" fn(Id, Sel)>(f)(object, i);
    }
    *r.state.lock().unwrap() = (2, 0);
    r.wake.notify_all();
    true
}

static FILL: Mutex<()> = Mutex::new(());

unsafe fn remember(class: Class, selector: Sel, method: Imp) {
    let _g = FILL.lock().unwrap();
    let mut cache = cls(class).cache.load(Relaxed);
    let count = read_at::<usize>(cache) + 1;
    let used: Vec<(usize, usize)> = (0..count + count / 2)
        .map(|k| read_at::<(usize, usize)>(cache + 16 + k * 16))
        .filter(|x| x.0 != 0)
        .collect();
    if used.iter().any(|x| x.0 == selector) {
        return;
    }
    let put = |t: usize, s: usize, f: usize| {
        let mut address = t + 16 + (s >> 4 & read_at::<usize>(t)) * 16;
        while read_at::<usize>(address) != 0 {
            address += 16;
        }
        write_at(address + 8, f);
        (*(address as *const AtomicUsize)).store(s, Release);
    };

    if (used.len() + 1) * 2 > count {
        let b = new_cache(class, count * 2);
        for (s, f) in used {
            put(b, s, f);
        }
        cls(class).cache.store(b, Release);
        cache = b;
    }
    put(cache, selector, method);
}

unsafe extern "C" fn nothing() -> usize {
    0
}

unsafe extern "C" fn slow(object: Id, selector: Sel, class: Class) -> Imp {
    let ready = initialize(class);
    if let Some(f) = method(class, selector) {
        if ready {
            remember(class, selector, f);
        }
        return f;
    }

    if runtime_of(class).system as u8 == 0 {
        let name = if runtime_of(class).meta {
            "resolveClassMethod:"
        } else {
            "resolveInstanceMethod:"
        };
        let k = if runtime_of(class).meta {
            runtime_of(class).other
        } else {
            class
        };
        if let Some(f) = method(isa(k), sel(name)) {
            if std::mem::transmute::<usize, unsafe extern "C" fn(Id, Sel, Sel) -> bool>(f)(
                k,
                sel(name),
                selector,
            ) {
                if let Some(f) = method(class, selector) {
                    return f;
                }
            }
        }
    }

    static SEEN: Mutex<Option<HashSet<(usize, usize)>>> = Mutex::new(None);
    if SEEN
        .lock()
        .unwrap()
        .get_or_insert_default()
        .insert((class, selector))
    {
        eprintln!(
            "yx: {}[{} {}] is not written yet",
            if runtime_of(class).meta { '+' } else { '-' },
            runtime_of(class).name,
            sel_name(selector)
        );
    }

    static STRICT: OnceLock<bool> = OnceLock::new();
    if *STRICT.get_or_init(|| std::env::var_os("YX_STRICT").is_some()) {
        sys::_exit(127);
    }
    let _ = object;
    nothing as *const () as usize
}

macro_rules! send {
    ($n:ident, $o:literal, $s:literal, $first:literal, $nil:literal) => {
        #[allow(non_snake_case)]
        #[unsafe(naked)]
        pub unsafe extern "C" fn $n() {
            naked_asm!(
                $first,
                concat!("mov r11, ", $s),
                "shr r11, 4",
                "and r11, [r10]",
                "shl r11, 4",
                "lea r11, [r10+r11+16]",
                "2:",
                concat!("cmp ", $s, ", [r11]"),
                "jne 3f",
                "jmp [r11+8]",
                "3:",
                "cmp qword ptr [r11], 0",
                "je 4f",
                "add r11, 16",
                "jmp 2b",
                "4:",
                "push rbp",
                "mov rbp, rsp",
                "push rdi",
                "push rsi",
                "push rdx",
                "push rcx",
                "push r8",
                "push r9",
                "push rax",
                "sub rsp, 136",
                "movups [rsp], xmm0",
                "movups [rsp+16], xmm1",
                "movups [rsp+32], xmm2",
                "movups [rsp+48], xmm3",
                "movups [rsp+64], xmm4",
                "movups [rsp+80], xmm5",
                "movups [rsp+96], xmm6",
                "movups [rsp+112], xmm7",
                concat!("mov rax, ", $o),
                concat!("mov rsi, ", $s),
                "mov rdi, rax",
                "mov rdx, [r10+8]",
                "call {f}",
                "mov r11, rax",
                "movups xmm0, [rsp]",
                "movups xmm1, [rsp+16]",
                "movups xmm2, [rsp+32]",
                "movups xmm3, [rsp+48]",
                "movups xmm4, [rsp+64]",
                "movups xmm5, [rsp+80]",
                "movups xmm6, [rsp+96]",
                "movups xmm7, [rsp+112]",
                "add rsp, 136",
                "pop rax",
                "pop r9",
                "pop r8",
                "pop rcx",
                "pop rdx",
                "pop rsi",
                "pop rdi",
                "pop rbp",
                "jmp r11",
                "5:",
                $nil,
                "ret",
                f = sym slow
            )
        }
    };
}
send!(
    objc_msgSend,
    "rdi",
    "rsi",
    "test rdi, rdi\njz 5f\nmov r10, [rdi]\nmov r10, [r10+16]",
    "xor eax, eax\nxor edx, edx\nxorps xmm0, xmm0\nxorps xmm1, xmm1"
);

send!(
    objc_msgSend_stret,
    "rsi",
    "rdx",
    "test rsi, rsi\njz 5f\nmov r10, [rsi]\nmov r10, [r10+16]",
    "mov rax, rdi"
);

send!(
    objc_msgSendSuper2,
    "rdi",
    "rsi",
    "mov r10, [rdi+8]\nmov r10, [r10+8]\nmov r10, [r10+16]\nmov rdi, [rdi]",
    ""
);
send!(
    objc_msgSendSuper2_stret,
    "rsi",
    "rdx",
    "mov r10, [rsi+8]\nmov r10, [r10+8]\nmov r10, [r10+16]\nmov rsi, [rsi]",
    ""
);

const WEAK: u32 = 1;
const LINKED: u32 = 2;
const DYING: u32 = 4;

unsafe fn flags(o: Id) -> &'static AtomicU32 {
    &*((o - 16) as *const AtomicU32)
}

unsafe fn count(o: Id) -> &'static AtomicI64 {
    &*((o - 8) as *const AtomicI64)
}

unsafe fn headless(o: Id) -> bool {
    runtime_of(isa(o)).headless
}

pub unsafe fn create(c: Class) -> Id {
    create_extra(c, 0)
}

pub unsafe fn create_extra(class: Class, extra: usize) -> Id {
    let runtime = runtime_of(class);
    let p = sys::calloc(1, runtime.size + extra + 16) as usize;
    assert!(p != 0, "out of memory");
    write_at(p + 8, 1i64);
    let o = p + 16;
    write_at(o, class);
    for p in &runtime.parts {
        (p.init)(o + p.off);
    }
    for (f, _) in &runtime.cxx {
        if *f != 0 {
            std::mem::transmute::<usize, unsafe extern "C" fn(Id, Sel)>(*f)(o, 0);
        }
    }
    o
}

unsafe fn dispose(object: Id) {
    let runtime = runtime_of(isa(object));
    for (_, f) in runtime.cxx.iter().rev() {
        if *f != 0 {
            std::mem::transmute::<usize, unsafe extern "C" fn(Id, Sel)>(*f)(object, 0);
        }
    }
    for p in runtime.parts.iter().rev() {
        (p.drop)(object + p.off);
    }
    if flags(object).load(Relaxed) & LINKED != 0 {
        let links = LINKS
            .lock()
            .unwrap()
            .get_or_insert_default()
            .remove(&object);
        for (_, v, p) in links.into_iter().flatten() {
            if p & 0xff != 0 {
                objc_release(v);
            }
        }
    }
    if flags(object).load(Relaxed) & WEAK != 0 {
        let mut weaks = WEAKS.lock().unwrap();
        for l in weaks
            .get_or_insert_default()
            .remove(&object)
            .into_iter()
            .flatten()
        {
            if read_at::<usize>(l) == object {
                write_at(l, 0usize);
            }
        }
    }
    sys::free((object - 16) as *mut _);
}

unsafe fn root_release(object: Id) {
    if count(object).fetch_sub(1, Release) == 1 {
        fence(Acquire);
        if flags(object).fetch_or(DYING, Relaxed) & DYING == 0 {
            msg!(object, "dealloc", () -> ());
        }
    }
}

thread_local! {
    static POOL: RefCell<Pool> = const { RefCell::new(Pool(vec![])) };
}

struct Pool(Vec<Id>);

impl Drop for Pool {
    fn drop(&mut self) {
        while let Some(object) = self.0.pop() {
            unsafe {
                objc_release(object);
            }
        }
    }
}

unsafe fn root_autorelease(o: Id) -> Id {
    if POOL.try_with(|p| p.borrow_mut().0.push(o)).is_err() {}
    o
}

pub fn pooled<R>(f: impl FnOnce() -> R) -> R {
    unsafe {
        let t = objc_autoreleasePoolPush();
        let r = f();
        objc_autoreleasePoolPop(t);
        r
    }
}

static WEAKS: Mutex<Option<HashMap<Id, Vec<usize>>>> = Mutex::new(None);

unsafe fn weak_drop(map: &mut HashMap<Id, Vec<usize>>, l: usize) {
    let object: Id = read_at(l);
    if object != 0 && !headless(object) {
        if let Some(list) = map.get_mut(&object) {
            list.retain(|x| *x != l);
            if list.is_empty() {
                map.remove(&object);
            }
        }
    }
}

unsafe fn weak_put(map: &mut HashMap<Id, Vec<usize>>, l: usize, object: Id) -> Id {
    let o = if object != 0 && !headless(object) && flags(object).load(Relaxed) & DYING != 0 {
        0
    } else {
        object
    };
    if o != 0 && !headless(o) {
        flags(o).fetch_or(WEAK, Relaxed);
        map.entry(o).or_default().push(l);
    }
    write_at(l, o);
    o
}

type Links = HashMap<Id, Vec<(usize, Id, usize)>>;

static LINKS: Mutex<Option<Links>> = Mutex::new(None);
static SYNC: (Mutex<Option<HashMap<Id, (u32, u32)>>>, Condvar) = (Mutex::new(None), Condvar::new());
static PROPS: Mutex<()> = Mutex::new(());

unsafe fn set_prop(me: Id, off: isize, value: Id, atomic: bool) {
    let a = me.wrapping_add_signed(off);
    let old: Id = if atomic {
        let _g = PROPS.lock().unwrap();
        let o = read_at(a);
        write_at(a, value);
        o
    } else {
        let o = read_at(a);
        write_at(a, value);
        o
    };
    objc_release(old);
}

unsafe fn copied(v: Id) -> Id {
    msg!(v, "copyWithZone:", (usize) -> Id, 0)
}

const FREE: i32 = 1 << 24;
const HELPERS: i32 = 1 << 25;
const GLOBAL: i32 = 1 << 28;

unsafe fn bits(b: usize, off: usize) -> &'static std::sync::atomic::AtomicI32 {
    &*((b + off) as *const _)
}

unsafe fn more(b: usize, off: usize) {
    let _ = bits(b, off).try_update(Relaxed, Relaxed, |value| {
        if value & 0xfffe == 0xfffe {
            None
        } else {
            Some(value + 2)
        }
    });
}

unsafe fn less(b: usize, off: usize) -> bool {
    bits(b, off)
        .try_update(AcqRel, Relaxed, |value| {
            if matches!(value & 0xfffe, 0 | 0xfffe) {
                None
            } else {
                Some(value - 2)
            }
        })
        .is_ok_and(|v| v & 0xfffe == 2)
}

pub unsafe fn make_block(invoke: usize, ctx: usize, done: Option<unsafe fn(usize)>) -> Id {
    unsafe extern "C" fn gone(b: usize) {
        let f: usize = read_at(b + 40);
        if f != 0 {
            std::mem::transmute::<usize, unsafe fn(usize)>(f)(read_at(b + 32));
        }
    }

    unsafe extern "C" fn keep(_: usize, _: usize) {}

    static D: OnceLock<[usize; 4]> = OnceLock::new();
    let d = D.get_or_init(|| {
        [
            0,
            48,
            keep as *const () as usize,
            gone as *const () as usize,
        ]
    });
    let b = sys::malloc(48) as usize;
    write_at(b, class("__NSMallocBlock__"));
    write_at(b + 8, FREE | HELPERS | 2);
    write_at(b + 12, 0i32);
    write_at(b + 16, invoke);
    write_at(b + 24, d.as_ptr() as usize);
    write_at(b + 32, ctx);
    write_at(b + 40, done.map_or(0, |f| f as usize));
    b
}

#[macro_export]
macro_rules! call_block {
    ($b:expr, ($($t:ty),*) -> $r:ty $(, $a:expr)*) => {{
        let b: usize = $b;
        std::mem::transmute::<usize, unsafe extern "C" fn(usize $(, $t)*) -> $r>(
            $crate::util::read_at(b + 16)
        )(b $(, $a)*)
    }};
}

pub fn cfstr(text: &str) -> Id {
    static T: Mutex<Option<HashMap<String, Id>>> = Mutex::new(None);
    let mut t = T.lock().unwrap();
    let map = t.get_or_insert_default();
    if let Some(o) = map.get(text) {
        return *o;
    }
    let (f, p, n) = if text.is_ascii() {
        (
            0x7c8usize,
            CString::new(text).unwrap().into_raw() as usize,
            text.len(),
        )
    } else {
        let mut w = wide(text);
        w.push(0);
        let n = w.len() - 1;
        (0x7d0, w.leak().as_ptr() as usize, n)
    };
    let o = Box::leak(Box::new([class("__NSCFConstantString"), f, p, n])).as_ptr() as usize;
    map.insert(text.into(), o);
    o
}

pub fn cell(v: usize) -> usize {
    Box::leak(Box::new(v)) as *const usize as usize
}

pub fn string_constants(map: &mut HashMap<&'static str, usize>, names: &'static str) {
    for n in names.split_whitespace() {
        let (n, t) = n.split_once('=').unwrap_or((n, n));
        map.insert(n, cell(cfstr(t)));
    }
}

pub unsafe fn string(text: &str) -> Id {
    let object = msg!(class("NSString"), "alloc", () -> Id);
    let o = msg!(
        object,
        "initWithBytes:length:encoding:",
        (*const u8, usize, usize) -> Id,
        text.as_ptr(),
        text.len(),
        4
    );
    objc_autorelease(o)
}

pub unsafe fn text(object: Id) -> String {
    if object == 0 {
        return String::new();
    }
    astr(msg!(object, "UTF8String", () -> *const u8))
}

crate::apis_c! {
    fn objc_retain(o: Id) -> Id {
        if o == 0 {
            return 0;
        }
        if runtime_of(isa(o)).custom.load(Relaxed) != 0 {
            return msg!(o, "retain", () -> Id);
        }
        count(o).fetch_add(1, Relaxed);
        o
    }

    fn objc_release(o: Id) {
        if o == 0 {
            return;
        }
        if runtime_of(isa(o)).custom.load(Relaxed) != 0 {
            msg!(o, "release", () -> ());
        } else {
            root_release(o);
        }
    }

    fn objc_autorelease(o: Id) -> Id {
        if o == 0 {
            return 0;
        }
        if runtime_of(isa(o)).custom.load(Relaxed) != 0 {
            return msg!(o, "autorelease", () -> Id);
        }
        root_autorelease(o)
    }

    fn objc_autoreleaseReturnValue(o: Id) -> Id {
        objc_autorelease(o)
    }

    fn objc_retainAutorelease(o: Id) -> Id {
        objc_autorelease(objc_retain(o))
    }

    fn objc_retainAutoreleaseReturnValue(o: Id) -> Id {
        objc_autorelease(objc_retain(o))
    }

    fn objc_retainAutoreleasedReturnValue(o: Id) -> Id {
        objc_retain(o)
    }

    fn objc_unsafeClaimAutoreleasedReturnValue(o: Id) -> Id {
        o
    }

    fn objc_alloc(c: Class) -> Id {
        msg!(c, "alloc", () -> Id)
    }

    fn objc_allocWithZone(c: Class) -> Id {
        msg!(c, "allocWithZone:", (usize) -> Id, 0)
    }

    fn objc_alloc_init(c: Class) -> Id {
        let o = msg!(c, "alloc", () -> Id);
        msg!(o, "init", () -> Id)
    }

    fn objc_opt_new(c: Class) -> Id {
        msg!(c, "new", () -> Id)
    }

    fn objc_opt_class(o: Id) -> Class {
        msg!(o, "class", () -> Class)
    }

    fn objc_opt_self(o: Id) -> Id {
        o
    }

    fn objc_opt_isKindOfClass(o: Id, c: Class) -> bool {
        msg!(o, "isKindOfClass:", (Class) -> bool, c)
    }

    fn objc_opt_respondsToSelector(o: Id, s: Sel) -> bool {
        msg!(o, "respondsToSelector:", (Sel) -> bool, s)
    }

    fn objc_autoreleasePoolPush() -> usize {
        POOL.try_with(|p| p.borrow().0.len() + 1).unwrap_or(1)
    }

    fn objc_autoreleasePoolPop(t: usize) {
        while let Some(object) = POOL
            .try_with(|pool| {
                let p = &mut pool.borrow_mut().0;
                if p.len() >= t {
                    p.pop()
                } else {
                    None
                }
            })
            .ok()
            .flatten()
        {
            objc_release(object);
        }
    }

    fn objc_storeStrong(l: usize, v: Id) {
        let old: Id = read_at(l);
        if old == v {
            return;
        }
        objc_retain(v);
        write_at(l, v);
        objc_release(old);
    }

    fn objc_initWeak(l: usize, o: Id) -> Id {
        let mut t = WEAKS.lock().unwrap();
        weak_put(t.get_or_insert_default(), l, o)
    }

    fn objc_storeWeak(l: usize, o: Id) -> Id {
        let mut weaks = WEAKS.lock().unwrap();
        let t = weaks.get_or_insert_default();
        weak_drop(t, l);
        weak_put(t, l, o)
    }

    fn objc_destroyWeak(l: usize) {
        let mut t = WEAKS.lock().unwrap();
        weak_drop(t.get_or_insert_default(), l);
    }

    fn objc_loadWeakRetained(l: usize) -> Id {
        let weaks = WEAKS.lock().unwrap();
        let object: Id = read_at(l);
        if object == 0 {
            return 0;
        }
        if headless(object) {
            drop(weaks);
            return objc_retain(object);
        }
        let mut n = count(object).load(Relaxed);
        loop {
            if n <= 0 || flags(object).load(Relaxed) & DYING != 0 {
                return 0;
            }
            match count(object).compare_exchange_weak(n, n + 1, Relaxed, Relaxed) {
                Ok(_) => return object,
                Err(v) => n = v,
            }
        }
    }

    fn objc_loadWeak(l: usize) -> Id {
        objc_autorelease(objc_loadWeakRetained(l))
    }

    fn objc_copyWeak(to: usize, from: usize) {
        let o = objc_loadWeakRetained(from);
        objc_initWeak(to, o);
        objc_release(o);
    }

    fn objc_moveWeak(to: usize, from: usize) {
        objc_copyWeak(to, from);
        objc_destroyWeak(from);
    }

    fn objc_setAssociatedObject(o: Id, k: usize, v: Id, p: usize) {
        if o == 0 {
            return;
        }
        let v = match p & 0xff {
            1 => objc_retain(v),
            3 => copied(v),
            _ => v,
        };
        if !headless(o) {
            flags(o).fetch_or(LINKED, Relaxed);
        }
        let old = {
            let mut links = LINKS.lock().unwrap();
            let list = links.get_or_insert_default().entry(o).or_default();
            let old = list.iter().position(|x| x.0 == k).map(|i| list.swap_remove(i));
            if v != 0 {
                list.push((k, v, p));
            }
            old
        };
        if let Some((_, object, p)) = old {
            if p & 0xff != 0 {
                objc_release(object);
            }
        }
    }

    fn objc_getAssociatedObject(o: Id, k: usize) -> Id {
        let links = LINKS
            .lock()
            .unwrap()
            .get_or_insert_default()
            .get(&o)
            .and_then(|l| l.iter().find(|x| x.0 == k))
            .map(|x| (objc_retain(x.1), x.2));
        links.map_or(0, |v| objc_autorelease(v.0))
    }

    fn objc_sync_enter(o: Id) -> i32 {
        if o == 0 {
            return 0;
        }
        let me = sys::gettid();
        let mut t = SYNC.0.lock().unwrap();
        loop {
            let e = t.get_or_insert_default().entry(o).or_insert((me, 0));
            if e.0 == me {
                e.1 += 1;
                return 0;
            }
            t = SYNC.1.wait(t).unwrap();
        }
    }

    fn objc_sync_exit(o: Id) -> i32 {
        if o == 0 {
            return 0;
        }
        let mut t = SYNC.0.lock().unwrap();
        let map = t.get_or_insert_default();
        let Some(e) = map.get_mut(&o) else { return -1 };
        if e.0 != sys::gettid() {
            return -1;
        }
        e.1 -= 1;
        if e.1 == 0 {
            map.remove(&o);
            SYNC.1.notify_all();
        }
        0
    }

    fn objc_getProperty(me: Id, s: Sel, off: isize, atomic: bool) -> Id {
        if me == 0 {
            return 0;
        }
        let a = me.wrapping_add_signed(off);
        if !atomic {
            return read_at(a);
        }
        let object = {
            let _g = PROPS.lock().unwrap();
            objc_retain(read_at(a))
        };
        objc_autorelease(object)
    }

    fn objc_setProperty_atomic(me: Id, s: Sel, v: Id, off: isize) {
        if me != 0 {
            set_prop(me, off, objc_retain(v), true);
        }
    }

    fn objc_setProperty_nonatomic(me: Id, s: Sel, v: Id, off: isize) {
        if me != 0 {
            set_prop(me, off, objc_retain(v), false);
        }
    }

    fn objc_setProperty_atomic_copy(me: Id, s: Sel, v: Id, off: isize) {
        if me != 0 {
            set_prop(me, off, copied(v), true);
        }
    }

    fn objc_setProperty_nonatomic_copy(me: Id, s: Sel, v: Id, off: isize) {
        if me != 0 {
            set_prop(me, off, copied(v), false);
        }
    }

    fn objc_enumerationMutation(o: Id) {
        eprintln!(
            "yx: a {} changed while the program was going through it",
            if o == 0 { "nil" } else { runtime_of(isa(o)).name }
        );
        sys::_exit(134);
    }

    fn objc_getClass(n: *const u8) -> Class {
        class_named(&astr(n)).unwrap_or(0)
    }

    fn objc_lookUpClass(n: *const u8) -> Class {
        class_named(&astr(n)).unwrap_or(0)
    }

    fn object_getClass(o: Id) -> Class {
        if o == 0 {
            0
        } else {
            isa(o)
        }
    }

    fn class_getName(c: Class) -> usize {
        if c == 0 {
            sel("nil")
        } else {
            sel(runtime_of(c).name)
        }
    }

    fn object_getClassName(o: Id) -> usize {
        if o == 0 {
            sel("nil")
        } else {
            sel(runtime_of(isa(o)).name)
        }
    }

    fn sel_registerName(n: *const u8) -> Sel {
        sel(&astr(n))
    }

    fn sel_getName(s: Sel) -> usize {
        s
    }

    fn objc_retainBlock(b: Id) -> Id {
        _Block_copy(b)
    }

    fn _Block_copy(b: Id) -> Id {
        if b == 0 {
            return 0;
        }
        let flags: i32 = read_at(b + 8);
        if flags & GLOBAL != 0 {
            return b;
        }
        if flags & FREE != 0 {
            more(b, 8);
            return b;
        }
        let d: usize = read_at(b + 24);
        let n: usize = read_at(d + 8);
        let c = sys::malloc(n) as usize;
        std::ptr::copy_nonoverlapping(b as *const u8, c as *mut u8, n);
        write_at(c, class("__NSMallocBlock__"));
        write_at(c + 8, flags & !0xffff | FREE | 2);
        if flags & HELPERS != 0 {
            std::mem::transmute::<usize, unsafe extern "C" fn(usize, usize)>(read_at(d + 16))(c, b);
        }
        c
    }

    fn _Block_release(b: Id) {
        if b == 0 {
            return;
        }
        let flags: i32 = read_at(b + 8);
        if flags & GLOBAL != 0 || flags & FREE == 0 {
            return;
        }
        if !less(b, 8) {
            return;
        }
        if flags & HELPERS != 0 {
            let d: usize = read_at(b + 24);
            std::mem::transmute::<usize, unsafe extern "C" fn(usize)>(read_at(d + 24))(b);
        }
        sys::free(b as *mut _);
    }

    fn _Block_object_assign(to: usize, v: usize, k: i32) {
        if k & 128 != 0 {
            write_at(to, v);
            return;
        }
        if k & 8 == 0 {
            write_at(
                to,
                if k & 7 == 7 {
                    _Block_copy(v)
                } else {
                    objc_retain(v)
                },
            );
            return;
        }

        let now: usize = read_at(v + 8);
        let flags: i32 = read_at(now + 16);
        if flags & FREE != 0 {
            more(now, 16);
            write_at(to, now);
            return;
        }
        let n = read_at::<u32>(now + 20) as usize;
        let c = sys::malloc(n) as usize;
        std::ptr::copy_nonoverlapping(now as *const u8, c as *mut u8, n);
        write_at(c, 0usize);
        write_at(c + 16, flags & !0xffff | FREE | 4);
        write_at(c + 8, c);
        write_at(now + 8, c);
        if flags & HELPERS != 0 {
            std::mem::transmute::<usize, unsafe extern "C" fn(usize, usize)>(read_at(now + 24))(c, now);
        }
        write_at(to, c);
    }

    fn _Block_object_dispose(v: usize, k: i32) {
        if k & 128 != 0 || v == 0 {
            return;
        }
        if k & 8 == 0 {
            if k & 7 == 7 {
                _Block_release(v);
            } else {
                objc_release(v);
            }
            return;
        }
        let now: usize = read_at(v + 8);
        let flags: i32 = read_at(now + 16);
        if flags & FREE == 0 || !less(now, 16) {
            return;
        }
        if flags & HELPERS != 0 {
            std::mem::transmute::<usize, unsafe extern "C" fn(usize)>(read_at(now + 32))(now);
        }
        sys::free(now as *mut _);
    }
}

pub fn functions(map: &mut HashMap<&'static str, usize>) {
    list(map);
    for (name, f) in [
        ("objc_msgSend", objc_msgSend as *const () as usize),
        (
            "objc_msgSend_stret",
            objc_msgSend_stret as *const () as usize,
        ),
        (
            "objc_msgSendSuper2",
            objc_msgSendSuper2 as *const () as usize,
        ),
        (
            "objc_msgSendSuper2_stret",
            objc_msgSendSuper2_stret as *const () as usize,
        ),
    ] {
        map.insert(name, f);
    }

    map.insert(
        "_objc_empty_cache",
        Box::leak(Box::new([0usize; 8])).as_ptr() as usize,
    );
    map.insert(
        "_objc_empty_vtable",
        Box::leak(Box::new([0usize; 8])).as_ptr() as usize,
    );
}

crate::classes! {
    class NSObject: NSObject [()] {
        + "alloc" "@@:"
        fn(me: Id, s: Sel) -> Id {
            msg!(me, "allocWithZone:", (usize) -> Id, 0)
        }

        + "allocWithZone:" "@@:^v"
        fn(me: Id, s: Sel, z: usize) -> Id {
            create(me)
        }

        + "new" "@@:"
        fn(me: Id, s: Sel) -> Id {
            let o = msg!(me, "alloc", () -> Id);
            msg!(o, "init", () -> Id)
        }

        + "initialize" "v@:"
        fn(me: Id, s: Sel) {}

        + "class" "#@:"
        fn(me: Id, s: Sel) -> Class {
            me
        }

        + "superclass" "#@:"
        fn(me: Id, s: Sel) -> Class {
            superclass(me)
        }

        + "isSubclassOfClass:" "B@:#"
        fn(me: Id, s: Sel, c: Class) -> bool {
            kind_of(me, c)
        }

        + "instancesRespondToSelector:" "B@::"
        fn(me: Id, s: Sel, q: Sel) -> bool {
            method(me, q).is_some()
        }

        + "instanceMethodForSelector:" "^?@::"
        fn(me: Id, s: Sel, q: Sel) -> Imp {
            method(me, q).unwrap_or(0)
        }

        + "conformsToProtocol:" "B@:@"
        fn(me: Id, s: Sel, p: Id) -> bool {
            conforms(me, p)
        }

        + "retain" "@@:"
        fn(me: Id, s: Sel) -> Id {
            me
        }

        + "release" "v@:"
        fn(me: Id, s: Sel) {}

        + "autorelease" "@@:"
        fn(me: Id, s: Sel) -> Id {
            me
        }

        + "copyWithZone:" "@@:^v"
        fn(me: Id, s: Sel, z: usize) -> Id {
            me
        }

        + "description" "@@:"
        fn(me: Id, s: Sel) -> Id {
            string(runtime_of(me).name)
        }

        - "init" "@@:"
        fn(me: Id, s: Sel) -> Id {
            me
        }

        - "dealloc" "v@:"
        fn(me: Id, s: Sel) {
            dispose(me);
        }

        - "retain" "@@:"
        fn(me: Id, s: Sel) -> Id {
            count(me).fetch_add(1, Relaxed);
            me
        }

        - "release" "v@:"
        fn(me: Id, s: Sel) {
            root_release(me);
        }

        - "autorelease" "@@:"
        fn(me: Id, s: Sel) -> Id {
            root_autorelease(me)
        }

        - "retainCount" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            if headless(me) {
                usize::MAX
            } else {
                count(me).load(Relaxed) as usize
            }
        }

        - "class" "#@:"
        fn(me: Id, s: Sel) -> Class {
            isa(me)
        }

        - "superclass" "#@:"
        fn(me: Id, s: Sel) -> Class {
            superclass(isa(me))
        }

        - "self" "@@:"
        fn(me: Id, s: Sel) -> Id {
            me
        }

        - "isEqual:" "B@:@"
        fn(me: Id, s: Sel, o: Id) -> bool {
            me == o
        }

        - "hash" "Q@:"
        fn(me: Id, s: Sel) -> usize {
            me >> 4
        }

        - "isProxy" "B@:"
        fn(me: Id, s: Sel) -> bool {
            false
        }

        - "isKindOfClass:" "B@:#"
        fn(me: Id, s: Sel, c: Class) -> bool {
            kind_of(isa(me), c)
        }

        - "isMemberOfClass:" "B@:#"
        fn(me: Id, s: Sel, c: Class) -> bool {
            isa(me) == c
        }

        - "respondsToSelector:" "B@::"
        fn(me: Id, s: Sel, q: Sel) -> bool {
            method(isa(me), q).is_some()
        }

        - "conformsToProtocol:" "B@:@"
        fn(me: Id, s: Sel, p: Id) -> bool {
            conforms(isa(me), p)
        }

        - "methodForSelector:" "^?@::"
        fn(me: Id, s: Sel, q: Sel) -> Imp {
            method(isa(me), q).unwrap_or(0)
        }

        - "performSelector:" "@@::"
        fn(me: Id, s: Sel, q: Sel) -> Id {
            std::mem::transmute::<*const (), unsafe extern "C" fn(Id, Sel) -> Id>(
                objc_msgSend as *const (),
            )(me, q)
        }

        - "performSelector:withObject:" "@@::@"
        fn(me: Id, s: Sel, q: Sel, a: Id) -> Id {
            std::mem::transmute::<*const (), unsafe extern "C" fn(Id, Sel, Id) -> Id>(
                objc_msgSend as *const (),
            )(me, q, a)
        }

        - "performSelector:withObject:withObject:" "@@::@@"
        fn(me: Id, s: Sel, q: Sel, a: Id, b: Id) -> Id {
            std::mem::transmute::<*const (), unsafe extern "C" fn(Id, Sel, Id, Id) -> Id>(
                objc_msgSend as *const (),
            )(me, q, a, b)
        }

        - "copy" "@@:"
        fn(me: Id, s: Sel) -> Id {
            msg!(me, "copyWithZone:", (usize) -> Id, 0)
        }

        - "mutableCopy" "@@:"
        fn(me: Id, s: Sel) -> Id {
            msg!(me, "mutableCopyWithZone:", (usize) -> Id, 0)
        }

        - "description" "@@:"
        fn(me: Id, s: Sel) -> Id {
            string(&format!("<{}: {me:#x}>", runtime_of(isa(me)).name))
        }

        - "className" "@@:"
        fn(me: Id, s: Sel) -> Id {
            string(runtime_of(msg!(me, "class", () -> Class)).name)
        }

        - "debugDescription" "@@:"
        fn(me: Id, s: Sel) -> Id {
            msg!(me, "description", () -> Id)
        }
    }

    class Protocol: NSObject [()] {}

    class __NSGlobalBlock__: NSObject [()] {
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

    class __NSStackBlock__: NSObject [()] {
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
            _Block_copy(me)
        }
    }

    class __NSMallocBlock__: NSObject [()] {
        - "retain" "@@:"
        fn(me: Id, s: Sel) -> Id {
            _Block_copy(me)
        }

        - "release" "v@:"
        fn(me: Id, s: Sel) {
            _Block_release(me);
        }

        - "autorelease" "@@:"
        fn(me: Id, s: Sel) -> Id {
            root_autorelease(me)
        }

        - "copyWithZone:" "@@:^v"
        fn(me: Id, s: Sel, z: usize) -> Id {
            _Block_copy(me)
        }
    }
}

unsafe fn protocol_names(p: usize, out: &mut Vec<String>) {
    if p == 0 {
        return;
    }
    let name = astr(read_at(p + 8));
    if out.contains(&name) {
        return;
    }
    out.push(name);
    protocol_list(read_at(p + 16), out);
}

unsafe fn protocol_list(l: usize, out: &mut Vec<String>) {
    if l != 0 {
        for k in 0..read_at::<usize>(l) {
            protocol_names(read_at(l + 8 + k * 8), out);
        }
    }
}

unsafe fn conforms(mut class: Class, p: Id) -> bool {
    if p == 0 {
        return false;
    }
    let name = astr(read_at(p + 8));
    while class != 0 {
        if runtime_of(class).protocols.lock().unwrap().contains(&name) {
            return true;
        }
        class = superclass(class);
    }
    false
}

unsafe fn read_methods(l: usize) -> Vec<(Sel, Imp, usize)> {
    if l == 0 {
        return vec![];
    }
    let (e, count) = (read_at::<u32>(l), read_at::<u32>(l + 4) as usize);

    if e >> 31 != 0 {
        return (0..count)
            .map(|k| {
                let a = l + 8 + k * 12;
                let at = |o: usize| (a + o).wrapping_add_signed(read_at::<i32>(a + o) as isize);
                (sel(&astr(read_at(at(0)))), at(8), at(4))
            })
            .collect();
    }
    let z = (e & 0xfffc) as usize;
    (0..count)
        .map(|k| {
            let a = l + 8 + k * z;
            (sel(&astr(read_at(a))), read_at(a + 16), read_at(a + 8))
        })
        .collect()
}

unsafe fn realize(class: Class, done: &mut HashSet<Class>) {
    if !done.insert(class) {
        return;
    }
    let sup: Class = read_at(class + 8);
    if sup != 0 {
        let name = class_name(sup, done);
        let known = NAMES
            .lock()
            .unwrap()
            .get_or_insert_default()
            .get(&*name)
            .copied();
        if known != Some(sup) {
            realize(sup, done);
        }
    }
    let m: Class = read_at(class);
    let (ro, mro): (usize, usize) = (
        read_at::<usize>(class + 32) & !7,
        read_at::<usize>(m + 32) & !7,
    );
    let name: &'static str = Box::leak(astr(read_at(ro + 24)).into_boxed_str());
    let (start, mut size) = (
        read_at::<u32>(ro + 4) as usize,
        read_at::<u32>(ro + 8) as usize,
    );
    let base = if sup == 0 { 0 } else { runtime_of(sup).size };
    if base > start {
        let l: usize = read_at(ro + 48);
        let list: Vec<usize> = if l == 0 {
            vec![]
        } else {
            (0..read_at::<u32>(l + 4) as usize)
                .map(|k| l + 8 + k * read_at::<u32>(l) as usize)
                .collect()
        };
        let al = list
            .iter()
            .map(|i| {
                let a: u32 = read_at(i + 24);
                if a > 31 {
                    8
                } else {
                    1usize << a
                }
            })
            .max()
            .unwrap_or(8)
            .max(8);
        let d = (base - start + al - 1) & !(al - 1);
        for i in list {
            let o: usize = read_at(i);
            if o != 0 {
                write_at(o, read_at::<u32>(o) + d as u32);
            }
        }
        size += d;
    }
    let l: usize = read_at(ro + 48);
    if l != 0 {
        IVARS.lock().unwrap().get_or_insert_default().insert(
            class,
            (
                l,
                read_at(ro + 56),
                ((start + 7) & !7) + size - read_at::<u32>(ro + 8) as usize,
            ),
        );
    }
    let methods = |l: usize| {
        read_methods(l)
            .into_iter()
            .map(|(s, f, t)| (s, (f, t)))
            .collect::<HashMap<_, _>>()
    };
    let (map, cm) = (methods(read_at(ro + 32)), methods(read_at(mro + 32)));
    let mut cxx = if sup == 0 {
        vec![]
    } else {
        runtime_of(sup).cxx.clone()
    };
    let own = |n: &str| map.get(&sel(n)).map_or(0, |f| f.0);
    let x = (own(".cxx_construct"), own(".cxx_destruct"));
    if x != (0, 0) {
        cxx.push(x);
    }
    let mut protocols = vec![];
    protocol_list(read_at(ro + 40), &mut protocols);
    let parts = if sup == 0 {
        vec![]
    } else {
        runtime_of(sup).parts.clone()
    };
    for (k, meta, methods) in [(class, false, map), (m, true, cm)] {
        let runtime = Runtime {
            name,
            size: if meta { 40 } else { size },
            meta,
            other: if meta { class } else { m },
            custom: AtomicU32::new(0),
            headless: meta,
            system: false,
            methods: Mutex::new(methods),
            parts: if meta { vec![] } else { parts.clone() },
            cxx: if meta { vec![] } else { cxx.clone() },
            protocols: Mutex::new(protocols.clone()),
            state: Mutex::new((0, 0)),
            wake: Condvar::new(),
            placeholder: false,
        };
        write_at(
            k + 32,
            Box::leak(Box::new(runtime)) as *const Runtime as usize,
        );
    }
    if sup != 0 {
        write_at(m, isa(isa(sup)));
        write_at(m + 8, isa(sup));
    }
    for k in [class, m] {
        cls(k).cache.store(new_cache(k, 4), Release);
        set_custom(k);
    }
    NAMES
        .lock()
        .unwrap()
        .get_or_insert_default()
        .insert(name, class);
}

static IVARS: Mutex<Option<HashMap<Class, (usize, usize, usize)>>> = Mutex::new(None);

pub unsafe fn variable(object: Id, name: &str) -> Option<(usize, String, bool)> {
    let mut c = isa(object);
    while c != 0 {
        let own = IVARS
            .lock()
            .unwrap()
            .get_or_insert_default()
            .get(&c)
            .copied();
        if let Some((l, map, start)) = own {
            for i in
                (0..read_at::<u32>(l + 4) as usize).map(|k| l + 8 + k * read_at::<u32>(l) as usize)
            {
                let (at, n): (usize, *const u8) = (read_at(i), read_at(i + 8));
                if at == 0 || n.is_null() || astr(n) != name {
                    continue;
                }
                let off = read_at::<u32>(at) as usize;

                let (mut p, mut w, mut weak) = (map, 0, false);
                if let (Some(k), true) = (off.checked_sub(start), map != 0) {
                    while w <= k / 8 {
                        let b = read_at::<u8>(p) as usize;
                        if b == 0 {
                            break;
                        }
                        w += b >> 4;
                        if w > k / 8 {
                            break;
                        }
                        w += b & 15;
                        weak = w > k / 8;
                        p += 1;
                    }
                }
                let t = astr(read_at(i + 16));
                return Some((object + off, t.split('"').step_by(2).collect(), weak));
            }
        }
        c = superclass(c);
    }
    None
}

unsafe fn class_name(class: Class, done: &HashSet<Class>) -> String {
    let d: usize = read_at(class + 32);
    if done.contains(&class)
        || NAMES
            .lock()
            .unwrap()
            .get_or_insert_default()
            .values()
            .any(|v| *v == class)
    {
        return runtime_of(class).name.into();
    }
    astr(read_at((d & !7) + 24))
}

static LOADS: Mutex<Vec<(Class, Imp)>> = Mutex::new(Vec::new());

pub unsafe fn load_image(sect: &dyn Fn(&str) -> Option<(usize, usize)>) {
    let each = |n: &str| -> Vec<usize> {
        sect(n).map_or(vec![], |(a, s)| (a..a + s).step_by(8).collect())
    };
    for a in each("__objc_selrefs") {
        write_at(a, sel(&astr(read_at(a))));
    }
    for a in each("__objc_protolist") {
        write_at(read_at::<usize>(a), class("Protocol"));
    }
    let mut done = HashSet::new();
    let list: Vec<Class> = each("__objc_classlist")
        .into_iter()
        .chain(each("__objc_nlclslist"))
        .map(|a| read_at(a))
        .collect();
    for c in &list {
        realize(*c, &mut done);
    }
    let load = sel("load");
    let mut loads: Vec<(Class, Imp)> = vec![];
    let mut seen = HashSet::new();
    for c in &list {
        let mut up = vec![];
        let mut k = *c;
        while k != 0 && !runtime_of(k).system {
            up.push(k);
            k = superclass(k);
        }
        for object in up.into_iter().rev() {
            if seen.insert(object) {
                if let Some(f) = runtime_of(isa(object)).methods.lock().unwrap().get(&load) {
                    loads.push((object, f.0));
                }
            }
        }
    }

    for a in each("__objc_catlist") {
        let k: usize = read_at(a);
        let class: Class = read_at(k + 8);
        if class == 0 {
            continue;
        }
        for (c, l) in [
            (class, read_at::<usize>(k + 16)),
            (isa(class), read_at(k + 24)),
        ] {
            for (s, f, t) in read_methods(l) {
                if s == load && runtime_of(c).meta {
                    loads.push((runtime_of(c).other, f));
                } else {
                    runtime_of(c).methods.lock().unwrap().insert(s, (f, t));
                }
            }
            set_custom(c);
        }
        let mut p = vec![];
        protocol_list(read_at(k + 32), &mut p);
        runtime_of(class).protocols.lock().unwrap().extend(p);
    }
    forget_caches();
    LOADS.lock().unwrap().extend(loads);
}

pub unsafe fn run_loads() {
    loop {
        let list = std::mem::take(&mut *LOADS.lock().unwrap());
        if list.is_empty() {
            return;
        }
        for (c, f) in list {
            pooled(|| {
                std::mem::transmute::<usize, unsafe extern "C" fn(Id, Sel)>(f)(c, sel("load"))
            });
        }
    }
}
