use std::collections::HashMap;

macro_rules! symbols {
    (
        $list:ident;
        $($($m:literal)|+ fn $n:ident($($a:ident: $t:ty),* $(,)?) $(-> $r:ty)? $b:block)*
    ) => {
        $(
            #[allow(clippy::too_many_arguments)]
            pub unsafe extern "C" fn $n($($a: $t),*) $(-> $r)? $b
        )*

        pub fn $list(v: &mut std::collections::HashMap<&'static str, usize>) {
            $($(v.insert($m, $n as *const () as usize);)+)*
        }
    };
}

macro_rules! constants {
    ($list:ident; $($m:literal = $s:expr),* $(,)?) => {
        pub fn $list(v: &mut std::collections::HashMap<&'static str, usize>) {
            $(v.insert($m, &raw const $s as usize);)*
        }
    };
}

pub mod demangle;
pub mod errors;
pub mod except;
pub mod extra;
pub mod files;
pub mod format;
pub mod locale;
pub mod stream;
pub mod text;
pub mod thread;
pub mod types;

pub type Pointer = *const ();

#[repr(transparent)]
pub struct Shared<T>(pub T);

unsafe impl<T> Sync for Shared<T> {}

#[repr(transparent)]
pub struct Var<T>(pub std::cell::UnsafeCell<T>);

unsafe impl<T> Sync for Var<T> {}

impl<T> Var<T> {
    pub const fn new(v: T) -> Self {
        Var(std::cell::UnsafeCell::new(v))
    }

    pub const fn pointer(&self) -> *mut T {
        self.0.get()
    }
}

macro_rules! virt {
    ($o:expr, $i:expr, ($($t:ty),*) -> $r:ty $(, $a:expr)*) => {{
        let o = $o as usize;
        let vt: usize = *(o as *const usize);
        std::mem::transmute::<usize, unsafe extern "C" fn(usize $(, $t)*) -> $r>(
            *((vt + $i * 8) as *const usize)
        )(o $(, $a)*)
    }};
    ($o:expr, $i:expr, ($($t:ty),*) -> () ; to $r:expr $(, $a:expr)*) => {{
        let o = $o as usize;
        let vt: usize = *(o as *const usize);
        std::mem::transmute::<usize, unsafe extern "C" fn(usize, usize $(, $t)*)>(
            *((vt + $i * 8) as *const usize)
        )(&raw mut *$r as usize, o $(, $a)*)
    }};
}

pub(crate) use virt;

#[inline]
pub unsafe fn new(count: usize) -> usize {
    let p = super::malloc(count.max(1));
    if p == 0 {
        return new_slow(count);
    }
    p
}

#[cold]
unsafe fn new_slow(count: usize) -> usize {
    loop {
        let h = except::NEW_HANDLER.load(std::sync::atomic::Ordering::Relaxed);
        if h == 0 {
            except::throw_bad_alloc()
        }
        std::mem::transmute::<usize, extern "C" fn()>(h)();
        let p = super::malloc(count.max(1));
        if p != 0 {
            return p;
        }
    }
}

#[inline]
pub unsafe fn delete(p: usize) {
    if p != 0 {
        super::free(p);
    }
}

symbols! { operators;
    "_Znwm" | "_Znam"
    fn op_new(n: usize) -> usize {
        new(n)
    }

    "_ZnwmRKSt9nothrow_t" | "_ZnamRKSt9nothrow_t"
    fn op_new_nothrow(n: usize, _t: usize) -> usize {
        super::malloc(n.max(1))
    }

    "_ZnwmSt11align_val_t" | "_ZnamSt11align_val_t"
    fn op_new_aligned(n: usize, a: usize) -> usize {
        let p = super::aligned(a, n.max(1));
        if p == 0 {
            except::throw_bad_alloc()
        }
        p
    }

    "_ZnwmSt11align_val_tRKSt9nothrow_t" | "_ZnamSt11align_val_tRKSt9nothrow_t"
    fn op_new_aligned_nothrow(n: usize, a: usize, _t: usize) -> usize {
        super::aligned(a, n.max(1))
    }

    "_ZdlPv" | "_ZdaPv" | "_ZdlPvm" | "_ZdaPvm" | "_ZdlPvRKSt9nothrow_t" | "_ZdaPvRKSt9nothrow_t"
    | "_ZdlPvSt11align_val_t" | "_ZdaPvSt11align_val_t" | "_ZdlPvmSt11align_val_t"
    | "_ZdaPvmSt11align_val_t" | "_ZdlPvSt11align_val_tRKSt9nothrow_t"
    | "_ZdaPvSt11align_val_tRKSt9nothrow_t"
    fn op_delete(p: usize) {
        delete(p)
    }
}

pub fn list(map: &mut HashMap<&'static str, usize>) {
    for f in [
        operators,
        types::list,
        except::list,
        except::constants,
        errors::list,
        errors::constants,
        errors::nested_constants,
        text::list,
        thread::list,
        thread::constants,
        locale::list,
        locale::constants,
        stream::list,
        stream::constants,
        extra::list,
        extra::constants,
        files::list,
        demangle::list,
    ] {
        f(map);
    }
}
