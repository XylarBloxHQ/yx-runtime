use std::cell::UnsafeCell;
use std::collections::HashMap;
use std::ffi::CStr;
use std::mem::{transmute, MaybeUninit};
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering::*;

use super::types::{self, catches, TypeInfo};
use super::virt;
use crate::mac::objc::{self, Id};
use crate::msg;
use crate::util::*;

#[link(name = "gcc_s")]
extern "C" {
    fn _Unwind_RaiseException(e: usize) -> i32;
    fn _Unwind_DeleteException(e: usize);
    fn _Unwind_SetGR(c: usize, r: i32, v: usize);
    fn _Unwind_SetIP(c: usize, v: usize);
    fn _Unwind_GetIP(c: usize) -> usize;
    fn _Unwind_GetLanguageSpecificData(c: usize) -> usize;
    fn _Unwind_GetRegionStart(c: usize) -> usize;
}

extern "C" {
    fn abort() -> !;
    fn fb_try(f: usize, a: usize) -> usize;
    fn fb_try_land();
}

const CLASS: u64 = 0x434c_4e47_432b_2b00;

#[repr(C)]
pub struct Exc {
    primary: usize,
    refs: AtomicUsize,
    ty: TypeInfo,
    dtor: usize,
    unexpected: usize,
    terminate: usize,
    next: *mut Exc,
    count: i32,
    switch: i32,
    spare: usize,
    spare2: usize,
    land: usize,
    adjusted: usize,
    class: u64,
    cleanup: usize,
    private: [usize; 2],
}

const SIZE: usize = size_of::<Exc>();
const UNWIND: usize = 96;
const _: () = assert!(SIZE == 128 && std::mem::offset_of!(Exc, class) == UNWIND);

#[repr(C)]
pub struct Globals {
    caught: *mut Exc,
    uncaught: u32,
}

thread_local! {
    static GLOBALS: UnsafeCell<Globals> = const {
        UnsafeCell::new(Globals {
            caught: std::ptr::null_mut(),
            uncaught: 0,
        })
    };
}

fn globals() -> *mut Globals {
    GLOBALS.with(|g| g.get())
}

unsafe fn exception_of(object: usize) -> *mut Exc {
    (object - SIZE) as *mut Exc
}

unsafe fn from_unwind(u: usize) -> *mut Exc {
    (u - UNWIND) as *mut Exc
}

unsafe fn native(u: usize) -> bool {
    read_at::<u64>(u) | 1 == CLASS | 1
}

unsafe fn primary(exception: *mut Exc) -> *mut Exc {
    if (*exception).class & 1 != 0 {
        exception_of((*exception).primary)
    } else {
        exception
    }
}

unsafe extern "C" fn unwind_done(_why: i32, u: usize) {
    let exception = from_unwind(u);
    if (*exception).class & 1 != 0 {
        drop_ref((*exception).primary);
        free(exception);
    } else {
        drop_ref(exception as usize + SIZE);
    }
}

unsafe fn free(e: *mut Exc) {
    crate::sys::free(e as *mut _);
}

unsafe fn take_ref(object: usize) {
    if object != 0 {
        (*exception_of(object)).refs.fetch_add(1, Relaxed);
    }
}

unsafe fn drop_ref(object: usize) {
    if object != 0 {
        let exception = exception_of(object);
        if (*exception).refs.fetch_sub(1, AcqRel) == 1 {
            if (*exception).dtor != 0 {
                transmute::<usize, unsafe extern "C" fn(usize)>((*exception).dtor)(object);
            }
            free(exception);
        }
    }
}

pub static NEW_HANDLER: AtomicUsize = AtomicUsize::new(0);
static TERMINATE: AtomicUsize = AtomicUsize::new(0);
static UNEXPECTED: AtomicUsize = AtomicUsize::new(0);

pub static UNCAUGHT: AtomicUsize = AtomicUsize::new(0);

unsafe fn raise(exception: *mut Exc) -> ! {
    let u = exception as usize + UNWIND;
    (*globals()).uncaught += 1;
    _Unwind_RaiseException(u);
    begin_catch(u);
    end((*exception).terminate)
}

unsafe fn end(handler: usize) -> ! {
    let h = if handler != 0 {
        handler
    } else {
        default_terminate as *const () as usize
    };
    let _ = attempt(|| transmute::<usize, unsafe extern "C" fn()>(h)());
    eprintln!("libc++abi: terminate_handler unexpectedly returned");
    abort()
}

unsafe extern "C" fn default_terminate() {
    let exception = (*globals()).caught;
    let text = |p: usize| CStr::from_ptr(p as *const _).to_string_lossy().into_owned();
    if exception.is_null() {
        eprintln!("libc++abi: terminating");
    } else if !native(exception as usize + UNWIND) {
        eprintln!("libc++abi: terminating due to uncaught foreign exception");
    } else {
        let p = primary(exception);
        let t = (*p).ty;
        let object = p as usize + SIZE;
        if read_at::<usize>(t) == types::first(&types::VT_OBJC) as usize {
            let o: Id = read_at(object);
            let h = UNCAUGHT.load(Acquire);
            if h != 0 {
                transmute::<usize, unsafe extern "C" fn(Id)>(h)(o);
            }
            let say = |s: Id| {
                if s == 0 {
                    "(nothing)".into()
                } else {
                    objc::text(s)
                }
            };
            if objc::responds(o, "reason") && objc::responds(o, "name") {
                eprintln!(
                    "*** Terminating app due to uncaught exception '{}', reason: '{}'",
                    say(msg!(o, "name", () -> Id)),
                    say(msg!(o, "reason", () -> Id))
                );
            }
            eprintln!(
                "libc++abi: terminating due to uncaught exception of type {}",
                text(read_at(t + 8))
            );
        } else {
            let name = text(read_at(t + 8));
            let n = super::demangle::demangle(&name).unwrap_or(name);
            let mut at = object;
            if catches(&raw const super::errors::TI_EXCEPTION as usize, t, &mut at) {
                eprintln!(
                    "libc++abi: terminating due to uncaught exception of type {n}: {}",
                    text(virt!(at, 2, () -> usize))
                );
            } else {
                eprintln!("libc++abi: terminating due to uncaught exception of type {n}");
            }
        }
    }
    abort()
}

std::arch::global_asm!(
    ".text",
    ".p2align 4",
    ".globl fb_try",
    ".hidden fb_try",
    ".type fb_try,@function",
    "fb_try:",
    ".cfi_startproc",
    ".cfi_personality 0x1b, {p}",
    "push rax",
    ".cfi_def_cfa_offset 16",
    "mov rax, rdi",
    "mov rdi, rsi",
    "call rax",
    "xor eax, eax",
    "pop rcx",
    ".cfi_def_cfa_offset 8",
    "ret",
    ".globl fb_try_land",
    ".hidden fb_try_land",
    "fb_try_land:",
    ".cfi_def_cfa_offset 16",
    "pop rcx",
    ".cfi_def_cfa_offset 8",
    "ret",
    ".cfi_endproc",
    ".size fb_try, .-fb_try",
    p = sym try_personality
);

unsafe extern "C" fn try_personality(_v: i32, act: i32, _class: u64, u: usize, ctx: usize) -> i32 {
    if act & 8 != 0 {
        return 8;
    }
    if act & 1 != 0 {
        return 6;
    }
    if act & 4 == 0 {
        return 8;
    }
    _Unwind_SetGR(ctx, 0, u);
    _Unwind_SetIP(ctx, fb_try_land as *const () as usize);
    7
}

pub unsafe fn attempt<R, F: FnOnce() -> R>(f: F) -> Result<R, usize> {
    struct Slot<F, R>(MaybeUninit<F>, MaybeUninit<R>);

    unsafe extern "C" fn go<R, F: FnOnce() -> R>(s: *mut Slot<F, R>) {
        (*s).1.write((*s).0.assume_init_read()());
    }
    let mut slot = Slot(MaybeUninit::new(f), MaybeUninit::<R>::uninit());
    let e = fb_try(go::<R, F> as *const () as usize, &raw mut slot as usize);
    if e == 0 {
        Ok(slot.1.assume_init())
    } else {
        Err(e)
    }
}
std::arch::global_asm!(
    ".globl fb_bottom",
    ".hidden fb_bottom",
    ".type fb_bottom,@function",
    "fb_bottom:",
    ".cfi_startproc",
    ".cfi_undefined rip",
    "push rax",
    ".cfi_def_cfa_offset 16",
    "mov rax, rdi",
    "mov rdi, rsi",
    "call rax",
    "ud2",
    ".cfi_endproc",
    ".size fb_bottom, .-fb_bottom"
);

pub fn bottom<F: FnOnce() -> std::convert::Infallible>(f: F) -> ! {
    extern "C" {
        fn fb_bottom(f: usize, a: usize) -> !;
    }

    unsafe extern "C" fn go<F: FnOnce() -> std::convert::Infallible>(f: *mut MaybeUninit<F>) {
        (*f).assume_init_read()();
    }
    unsafe {
        fb_bottom(
            go::<F> as *const () as usize,
            &mut MaybeUninit::new(f) as *mut _ as usize,
        )
    }
}

pub unsafe fn resume(u: usize) -> ! {
    _Unwind_RaiseException(u);
    begin_catch(u);
    end(TERMINATE.load(Acquire))
}

pub unsafe fn caught(u: usize, f: impl FnOnce() -> bool) {
    begin_catch(u);
    if f() {
        rethrow()
    }
    end_catch()
}

unsafe fn uleb(p: &mut usize) -> usize {
    let (mut v, mut s) = (0, 0);
    loop {
        let byte: u8 = read_at(*p);
        *p += 1;
        v |= ((byte & 0x7f) as usize) << s;
        s += 7;
        if byte & 0x80 == 0 {
            return v;
        }
    }
}

unsafe fn sleb(p: &mut usize) -> isize {
    let (mut value, mut s) = (0isize, 0);
    loop {
        let byte: u8 = read_at(*p);
        *p += 1;
        value |= ((byte & 0x7f) as isize) << s;
        s += 7;
        if byte & 0x80 == 0 {
            return if s < 64 && byte & 0x40 != 0 {
                value | -1 << s
            } else {
                value
            };
        }
    }
}

unsafe fn pointer(p: &mut usize, enc: u8) -> usize {
    let at = *p;
    let v = match enc & 15 {
        0 | 4 | 12 => {
            *p += 8;
            read_at::<usize>(at)
        }
        3 => {
            *p += 4;
            read_at::<u32>(at) as usize
        }
        11 => {
            *p += 4;
            read_at::<i32>(at) as usize
        }
        2 => {
            *p += 2;
            read_at::<u16>(at) as usize
        }
        10 => {
            *p += 2;
            read_at::<i16>(at) as usize
        }
        9 => sleb(p) as usize,
        _ => uleb(p),
    };
    if v == 0 {
        return 0;
    }
    let v = if enc & 0x70 == 0x10 {
        v.wrapping_add(at)
    } else {
        v
    };
    if enc & 0x80 != 0 {
        read_at(v)
    } else {
        v
    }
}

enum Found {
    Nothing,
    Cleanup(usize),
    Handler {
        land: usize,
        switch: i32,
        adjusted: usize,
    },
    Forbidden,
}

unsafe fn scan(ctx: usize, u: usize, handlers: bool) -> Found {
    let mut p = _Unwind_GetLanguageSpecificData(ctx);
    if p == 0 {
        return Found::Nothing;
    }
    let start = _Unwind_GetRegionStart(ctx);
    let ip = _Unwind_GetIP(ctx) - 1 - start;
    let byte = |p: &mut usize| {
        *p += 1;
        read_at::<u8>(*p - 1)
    };
    let e = byte(&mut p);
    let lands = if e == 0xff { start } else { pointer(&mut p, e) };
    let te = byte(&mut p);
    let types = if te == 0xff {
        0
    } else {
        let n = uleb(&mut p);
        p + n
    };
    let ce = byte(&mut p);
    let n = uleb(&mut p);
    let actions = p + n;
    while p < actions {
        let (s, l, land, act) = (
            pointer(&mut p, ce),
            pointer(&mut p, ce),
            pointer(&mut p, ce),
            uleb(&mut p),
        );
        if ip < s {
            break;
        }
        if ip >= s + l {
            continue;
        }
        if land == 0 {
            return Found::Nothing;
        }
        let land = lands + land;
        if act == 0 {
            return Found::Cleanup(land);
        }
        let mut a = actions + act - 1;
        let mut cleanup = false;
        let size = match te & 15 {
            2 | 10 => 2,
            3 | 11 => 4,
            _ => 8,
        };
        let ty = |i: usize| {
            let mut q = types - i * size;
            pointer(&mut q, te)
        };
        let (t, object) = if native(u) {
            let e = primary(from_unwind(u));
            ((*e).ty, e as usize + SIZE)
        } else {
            (0, u + 32)
        };
        loop {
            let f = sleb(&mut a);
            let here = a;
            let next = sleb(&mut a);
            if f == 0 {
                cleanup = true;
            } else if handlers {
                let mut at = object;
                let hit = if f > 0 {
                    let c = ty(f as usize);
                    c == 0 || t != 0 && catches(c, t, &mut at)
                } else {
                    let mut q = types + (-f) as usize - 1;
                    loop {
                        let i = uleb(&mut q);
                        if i == 0 {
                            break true;
                        }
                        if t != 0 && catches(ty(i), t, &mut { object }) {
                            break false;
                        }
                    }
                };
                if hit {
                    return Found::Handler {
                        land,
                        switch: f as i32,
                        adjusted: at,
                    };
                }
            }
            if next == 0 {
                return if cleanup {
                    Found::Cleanup(land)
                } else {
                    Found::Nothing
                };
            }
            a = here.wrapping_add_signed(next);
        }
    }
    Found::Forbidden
}

unsafe extern "C" fn personality(version: i32, act: i32, _class: u64, u: usize, ctx: usize) -> i32 {
    if version != 1 {
        return 3;
    }
    let go = |land: usize, switch: isize| {
        _Unwind_SetGR(ctx, 0, u);
        _Unwind_SetGR(ctx, 1, switch as usize);
        _Unwind_SetIP(ctx, land);
        7
    };
    if act & 4 != 0 && native(u) {
        let e = from_unwind(u);
        return go((*e).land, (*e).switch as isize);
    }
    match scan(ctx, u, act & 8 == 0 && act & 5 != 0) {
        Found::Nothing => 8,
        Found::Forbidden => {
            if act & 8 != 0 {
                return 8;
            }
            begin_catch(u);
            end(TERMINATE.load(Acquire))
        }
        Found::Cleanup(l) => {
            if act & 1 != 0 {
                8
            } else {
                go(l, 0)
            }
        }
        Found::Handler {
            land,
            switch,
            adjusted,
        } => {
            if act & 1 != 0 {
                if native(u) {
                    let exception = from_unwind(u);
                    (*exception).land = land;
                    (*exception).switch = switch;
                    (*exception).adjusted = adjusted;
                }
                return 6;
            }
            go(land, switch as isize)
        }
    }
}

unsafe extern "C" fn objc_done(e: usize) {
    objc::objc_release(read_at(e));
}

pub unsafe fn objc_catches(type_info: TypeInfo, t: TypeInfo, at: *mut usize) -> bool {
    if read_at::<usize>(t) != types::first(&types::VT_OBJC) as usize {
        return false;
    }
    let object: Id = read_at(*at);
    let mut k: usize = read_at(type_info + 16);
    if type_info != &raw const EH_ID as usize {
        if k == 0 && type_info == &raw const EH_NSEXCEPTION as usize {
            k = objc::class("NSException");
        }
        if k == 0 || object == 0 || !objc::kind_of(objc::isa(object), k) {
            return false;
        }
    }
    *at = object;
    true
}

static EH_ID: types::Single = super::Shared([
    types::first(&types::VT_OBJC),
    c"id".as_ptr() as super::Pointer,
    std::ptr::null(),
]);

static EH_NSEXCEPTION: types::Single = super::Shared([
    types::first(&types::VT_OBJC),
    c"NSException".as_ptr() as super::Pointer,
    std::ptr::null(),
]);

pub fn constants(map: &mut HashMap<&'static str, usize>) {
    map.insert("OBJC_EHTYPE_id", &raw const EH_ID as usize);
    map.insert(
        "OBJC_EHTYPE_$_NSException",
        &raw const EH_NSEXCEPTION as usize,
    );
}

unsafe fn class_name(object: Id) -> usize {
    static N: std::sync::Mutex<Vec<(usize, usize)>> = std::sync::Mutex::new(vec![]);
    if object == 0 {
        return c"nil".as_ptr() as usize;
    }
    let c = objc::isa(object);
    let mut n = N.lock().unwrap();
    n.iter().find(|x| x.0 == c).map(|x| x.1).unwrap_or_else(|| {
        let s = std::ffi::CString::new(objc::runtime_of(c).name.to_string())
            .unwrap_or_default()
            .into_raw() as usize;
        n.push((c, s));
        s
    })
}

pub unsafe fn objc_throw(object: Id) -> ! {
    let e = allocate(32);
    write_at(e, objc::objc_retain(object));
    write_at(e + 8, types::first(&types::VT_OBJC));
    write_at(e + 16, class_name(object));
    write_at(e + 24, if object == 0 { 0 } else { objc::isa(object) });
    throw(e, e + 8, objc_done as *const () as usize)
}

unsafe extern "C" fn personality_objc(
    version: i32,
    act: i32,
    class: u64,
    u: usize,
    ctx: usize,
) -> i32 {
    personality(version, act, class, u, ctx)
}

#[cold]
pub unsafe fn throw_new(
    size: usize,
    ti: *const (),
    end: unsafe extern "C" fn(usize),
    f: impl FnOnce(usize),
) -> ! {
    let e = allocate(size);
    f(e);
    throw(e, ti as usize, end as *const () as usize)
}

pub unsafe fn unthrown(
    size: usize,
    type_info: TypeInfo,
    end: usize,
    f: impl FnOnce(usize),
) -> usize {
    let o = allocate(size);
    f(o);
    let exception = exception_of(o);
    (*exception).refs = AtomicUsize::new(1);
    (*exception).ty = type_info;
    (*exception).dtor = end;
    o
}

pub fn text_end_address() -> usize {
    super::errors::text_end as *const () as usize
}

pub unsafe fn rethrow_ptr(o: usize) -> ! {
    let exception = crate::sys::malloc(SIZE) as *mut Exc;
    exception.write_bytes(0, 1);
    (*exception).primary = o;
    (*exception).ty = (*exception_of(o)).ty;
    (*exception).terminate = TERMINATE.load(Acquire);
    (*exception).class = CLASS | 1;
    (*exception).cleanup = unwind_done as *const () as usize;
    raise(exception)
}

pub use super::errors::{
    throw_bad_alloc, throw_invalid_argument, throw_length_error, throw_out_of_range,
    throw_runtime_error,
};

symbols! { list;
    "__gxx_personality_v0"
    fn gxx_personality(version: i32, act: i32, class: u64, u: usize, ctx: usize) -> i32 {
        personality(version, act, class, u, ctx)
    }

    "__objc_personality_v0"
    fn objc_personality(version: i32, act: i32, class: u64, u: usize, ctx: usize) -> i32 {
        personality_objc(version, act, class, u, ctx)
    }

    "__cxa_allocate_exception"
    fn allocate(n: usize) -> usize {
        let exception = crate::sys::malloc(SIZE + n) as *mut Exc;
        if exception.is_null() {
            end(TERMINATE.load(Acquire))
        }
        exception.write_bytes(0, 1);
        exception as usize + SIZE
    }

    "__cxa_free_exception"
    fn free_exception(o: usize) {
        free(exception_of(o))
    }

    "__cxa_throw"
    fn throw(o: usize, ti: TypeInfo, dtor: usize) -> ! {
        let exception = exception_of(o);
        (*exception).refs = AtomicUsize::new(1);
        (*exception).ty = ti;
        (*exception).dtor = dtor;
        (*exception).unexpected = UNEXPECTED.load(Relaxed);
        (*exception).terminate = TERMINATE.load(Acquire);
        (*exception).class = CLASS;
        (*exception).cleanup = unwind_done as *const () as usize;
        raise(exception)
    }

    "__cxa_get_exception_ptr"
    fn get_exception_ptr(u: usize) -> usize {
        (*from_unwind(u)).adjusted
    }

    "__cxa_begin_catch" | "objc_begin_catch"
    fn begin_catch(u: usize) -> usize {
        let g = &mut *globals();
        let exception = from_unwind(u);
        if !native(u) {
            if !g.caught.is_null() {
                end(TERMINATE.load(Acquire))
            }
            g.caught = exception;
            return u + 32;
        }
        (*exception).count = (*exception).count.abs() + 1;
        if g.caught != exception {
            (*exception).next = g.caught;
            g.caught = exception;
        }
        g.uncaught = g.uncaught.wrapping_sub(1);
        (*exception).adjusted
    }

    "__cxa_end_catch" | "objc_end_catch"
    fn end_catch() {
        let g = &mut *globals();
        let exception = g.caught;
        if exception.is_null() {
            return;
        }
        if !native(exception as usize + UNWIND) {
            g.caught = std::ptr::null_mut();
            _Unwind_DeleteException(exception as usize + UNWIND);
            return;
        }
        if (*exception).count < 0 {
            (*exception).count += 1;
            if (*exception).count == 0 {
                g.caught = (*exception).next;
            }
            return;
        }
        (*exception).count -= 1;
        if (*exception).count == 0 {
            g.caught = (*exception).next;
            if (*exception).class & 1 != 0 {
                let p = (*exception).primary;
                free(exception);
                drop_ref(p);
            } else {
                drop_ref(exception as usize + SIZE);
            }
        }
    }

    "__cxa_rethrow" | "objc_exception_rethrow"
    fn rethrow() -> ! {
        let g = &mut *globals();
        let exception = g.caught;
        if exception.is_null() {
            end(TERMINATE.load(Acquire))
        }
        let u = exception as usize + UNWIND;
        if native(u) {
            (*exception).count = -(*exception).count;
            g.uncaught += 1;
        } else {
            g.caught = std::ptr::null_mut();
        }
        _Unwind_RaiseException(u);
        begin_catch(u);
        end(TERMINATE.load(Acquire))
    }

    "__cxa_get_globals" | "__cxa_get_globals_fast"
    fn get_globals() -> *mut Globals {
        globals()
    }

    "__cxa_current_exception_type"
    fn current_type() -> TypeInfo {
        let exception = (*globals()).caught;
        if exception.is_null() || !native(exception as usize + UNWIND) {
            0
        } else {
            (*primary(exception)).ty
        }
    }

    "__cxa_current_primary_exception"
    fn current_primary() -> usize {
        let exception = (*globals()).caught;
        if exception.is_null() || !native(exception as usize + UNWIND) {
            return 0;
        }
        let o = primary(exception) as usize + SIZE;
        take_ref(o);
        o
    }

    "__cxa_increment_exception_refcount"
    fn exc_retain(o: usize) {
        take_ref(o)
    }

    "__cxa_decrement_exception_refcount"
    fn exc_release(o: usize) {
        drop_ref(o)
    }

    "__cxa_rethrow_primary_exception"
    fn rethrow_primary(o: usize) {
        if o != 0 {
            take_ref(o);
            rethrow_ptr(o)
        }
    }

    "__cxa_uncaught_exceptions" | "_ZSt19uncaught_exceptionsv"
    fn uncaught() -> u32 {
        (*globals()).uncaught
    }

    "__cxa_uncaught_exception" | "_ZSt18uncaught_exceptionv"
    fn uncaught_any() -> bool {
        (*globals()).uncaught != 0
    }

    "__cxa_call_unexpected"
    fn call_unexpected(u: usize) -> ! {
        begin_catch(u);
        end(TERMINATE.load(Acquire))
    }

    "__cxa_pure_virtual"
    fn pure_virtual() -> ! {
        eprintln!("libc++abi: Pure virtual function called!");
        abort()
    }

    "__cxa_deleted_virtual"
    fn deleted_virtual() -> ! {
        eprintln!("libc++abi: Deleted virtual function called!");
        abort()
    }

    "_ZSt9terminatev" | "objc_terminate"
    fn terminate() -> ! {
        let g = &*globals();
        let own = if !g.caught.is_null() && native(g.caught as usize + UNWIND) {
            (*g.caught).terminate
        } else {
            0
        };
        end(if own != 0 {
            own
        } else {
            TERMINATE.load(Acquire)
        })
    }

    "_ZSt13set_terminatePFvvE"
    fn set_terminate(f: usize) -> usize {
        let o = TERMINATE.swap(f, AcqRel);
        if o == 0 {
            default_terminate as *const () as usize
        } else {
            o
        }
    }

    "_ZSt13get_terminatev"
    fn get_terminate() -> usize {
        let o = TERMINATE.load(Acquire);
        if o == 0 {
            default_terminate as *const () as usize
        } else {
            o
        }
    }

    "_ZSt14set_unexpectedPFvvE"
    fn set_unexpected(f: usize) -> usize {
        UNEXPECTED.swap(f, AcqRel)
    }

    "_ZSt14get_unexpectedv"
    fn get_unexpected() -> usize {
        UNEXPECTED.load(Acquire)
    }

    "_ZSt15set_new_handlerPFvvE"
    fn set_new_handler(f: usize) -> usize {
        NEW_HANDLER.swap(f, AcqRel)
    }

    "_ZSt15get_new_handlerv"
    fn get_new_handler() -> usize {
        NEW_HANDLER.load(Acquire)
    }

    "_ZSt17current_exceptionv"
    fn current_exception(r: *mut usize) -> *mut usize {
        *r = current_primary();
        r
    }

    "_ZSt17rethrow_exceptionSt13exception_ptr"
    fn rethrow_exception(p: *const usize) -> ! {
        rethrow_primary(*p);
        terminate()
    }

    "_ZNSt13exception_ptrC1ERKS_" | "_ZNSt13exception_ptrC2ERKS_"
    fn ptr_copy(p: *mut usize, o: *const usize) -> *mut usize {
        *p = *o;
        take_ref(*p);
        p
    }

    "_ZNSt13exception_ptrD1Ev" | "_ZNSt13exception_ptrD2Ev"
    fn ptr_end(p: *mut usize) {
        drop_ref(*p)
    }

    "_ZNSt13exception_ptraSERKS_"
    fn ptr_set(p: *mut usize, o: *const usize) -> *mut usize {
        let (old, new) = (*p, *o);
        if old != new {
            take_ref(new);
            *p = new;
            drop_ref(old);
        }
        p
    }

    "_ZNSt13exception_ptr31__from_native_exception_pointerEPv"
    fn ptr_from(r: *mut usize, o: usize) -> *mut usize {
        *r = o;
        take_ref(o);
        r
    }

    "__cxa_guard_acquire"
    fn guard_acquire(g: usize) -> i32 {
        let done = &*(g as *const std::sync::atomic::AtomicU8);
        let s = &*((g + 4) as *const std::sync::atomic::AtomicU32);
        loop {
            if done.load(Acquire) != 0 {
                return 0;
            }
            match s.compare_exchange(0, 1, Acquire, Relaxed) {
                Ok(_) => {
                    if done.load(Acquire) != 0 {
                        s.store(0, Release);
                        return 0;
                    }
                    return 1;
                }
                Err(_) => {
                    if s.swap(2, Acquire) == 0 {
                        s.store(0, Release);
                        continue;
                    }
                    crate::sys::futex_wait(g + 4, 2, u32::MAX);
                }
            }
        }
    }

    "__cxa_guard_release"
    fn guard_release(g: usize) {
        (*(g as *const std::sync::atomic::AtomicU8)).store(1, Release);
        guard_abort(g)
    }

    "__cxa_guard_abort"
    fn guard_abort(g: usize) {
        if (*((g + 4) as *const std::sync::atomic::AtomicU32)).swap(0, Release) == 2 {
            crate::sys::futex_wake(g + 4, i32::MAX);
        }
    }

    "objc_exception_throw"
    fn objc_exception_throw(o: Id) -> ! {
        objc_throw(o)
    }

    "objc_setUncaughtExceptionHandler"
    fn objc_set_uncaught(f: usize) -> usize {
        UNCAUGHT.swap(f, AcqRel)
    }
}
