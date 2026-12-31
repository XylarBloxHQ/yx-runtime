use std::collections::HashMap;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering::*;
use std::sync::{Mutex, OnceLock};

use super::objc::*;
use crate::msg;
use crate::util::*;

#[macro_export]
macro_rules! cls {
    ($n:literal) => {{
        static C: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        $crate::mac::foundation::cached_class(&C, $n)
    }};
}

#[macro_export]
macro_rules! is {
    ($o:expr, $n:literal) => {{
        let o: $crate::mac::objc::Id = $o;
        o != 0 && $crate::mac::objc::kind_of($crate::mac::objc::isa(o), $crate::cls!($n))
    }};
}

#[macro_export]
macro_rules! variadic {
    (
        $f:ident,
        $(
            $n:ident {
                $(
                    $k:tt $sel:literal $enc:literal fn(
                        $($a:ident: $t:ty),* ; $v:ident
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
                    #[allow(unused_variables)]
                    unsafe extern "C" fn f($($a: $t),*, mut $v: ...) $(-> $r)? {
                        let mut $v = $crate::mac::foundation::VarArgs(&mut $v as *mut _ as usize);
                        $b
                    }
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
macro_rules! partly {
    ($($t:tt)*) => {{
        static O: std::sync::Once = std::sync::Once::new();
        O.call_once(|| eprintln!("yx: {}", format!($($t)*)));
    }};
}

mod archive;
mod array;
mod bundle;
mod charset;
mod data;
pub mod date;
mod dict;
mod events;
mod exception;
mod files;
mod format;
mod keyboard;
mod kvc;
mod notify;
mod number;
mod plist;
mod process;
mod runloop;
mod set;
mod string;
mod task;
mod thread;
mod types;
mod url;

pub use array::*;
pub use bundle::{main_bundle, program_path};
pub use charset::*;
pub use data::*;
pub use date::{date, languages, time_of};
pub use dict::*;
pub use exception::*;
pub use format::VarArgs;
pub use kvc::{did_change, will_change};
pub use notify::post;
pub use number::*;
pub use plist::{plist_binary, plist_read, plist_xml, uid, Uid};
pub use runloop::{
    absolute_now, adopt_loop, current_loop, main_loop, new_loop, perform_on, run_mode, stop_main,
    timer, unwatch, wake_main, watch, watch_on, watch_shared, EPOCH_2001,
};
pub use set::*;
pub use string::*;
pub use url::{file_url, path_of, url, url_text};

pub fn cached_class(atomic: &AtomicUsize, name: &str) -> Class {
    let k = atomic.load(Relaxed);
    if k != 0 {
        return k;
    }
    let k = class(name);
    atomic.store(k, Relaxed);
    k
}

#[repr(C)]
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Range {
    pub at: usize,
    pub length: usize,
}

pub const NONE: Range = Range {
    at: NOT_FOUND,
    length: 0,
};

pub const NOT_FOUND: usize = i64::MAX as usize;

pub unsafe fn equal(a: Id, b: Id) -> bool {
    a == b || a != 0 && b != 0 && msg!(a, "isEqual:", (Id) -> i8, b) != 0
}

pub unsafe fn hash(o: Id) -> usize {
    msg!(o, "hash", () -> usize)
}

pub unsafe fn describe(object: Id) -> String {
    if object == 0 {
        "(null)".into()
    } else {
        text(msg!(object, "description", () -> Id))
    }
}

pub unsafe fn copy(o: Id) -> Id {
    msg!(o, "copyWithZone:", (usize) -> Id, 0)
}

pub unsafe fn auto(o: Id) -> Id {
    objc_autorelease(o)
}

static TYPES: Mutex<Vec<(&'static str, Class)>> = Mutex::new(Vec::new());

pub fn type_id(name: &'static str) -> usize {
    let c = class(name);
    let mut t = TYPES.lock().unwrap();
    if let Some(i) = t.iter().position(|x| x.1 == c) {
        return i + 1;
    }
    t.push((name, c));
    t.len()
}

macro_rules! type_ids {
    ($($f:ident $c:literal)*) => {
        crate::apis_c! { $(fn $f() -> usize { type_id($c) })* }
    };
}

mod ids {
    use super::type_id;
    type_ids! {
        CFStringGetTypeID "NSString"
        CFArrayGetTypeID "NSArray"
        CFDictionaryGetTypeID "NSDictionary"
        CFSetGetTypeID "NSSet"
        CFBagGetTypeID "NSCountedSet"
        CFBooleanGetTypeID "__NSCFBoolean"
        CFNumberGetTypeID "NSNumber"
        CFDataGetTypeID "NSData"
        CFDateGetTypeID "NSDate"
        CFNullGetTypeID "NSNull"
        CFErrorGetTypeID "NSError"
        CFURLGetTypeID "NSURL"
        CFUUIDGetTypeID "NSUUID"
        CFAllocatorGetTypeID "__NSCFAllocator"
        CFLocaleGetTypeID "NSLocale"
        CFTimeZoneGetTypeID "NSTimeZone"
        CFBundleGetTypeID "NSBundle"
        CFRunLoopGetTypeID "NSRunLoop"
        CFRunLoopSourceGetTypeID "__NSCFRunLoopSource"
        CFRunLoopObserverGetTypeID "__NSCFRunLoopObserver"
        CFRunLoopTimerGetTypeID "NSTimer"
        CFCharacterSetGetTypeID "NSCharacterSet"
        CFAttributedStringGetTypeID "NSAttributedString"
        CFNotificationCenterGetTypeID "NSNotificationCenter"
        CFReadStreamGetTypeID "NSInputStream"
        CFWriteStreamGetTypeID "NSOutputStream"
    }
}

mod base {
    use super::*;

    #[derive(Default)]
    pub struct Allocator(pub std::cell::Cell<[usize; 9]>);

    crate::classes! {
        class __NSCFAllocator: NSObject [Allocator] {}

        class NSNull: NSObject [()] {
            + "null" "@@:"
            fn(me: Id, s: Sel) -> Id {
                null()
            }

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

            - "description" "@@:"
            fn(me: Id, s: Sel) -> Id {
                cfstr("<null>")
            }
        }
    }

    unsafe fn context(a: Id) -> Option<[usize; 9]> {
        try_ivars::<Allocator>(a)
            .map(|c| c.0.get())
            .filter(|c| c[5] != 0)
    }

    crate::apis_c! {
        fn CFRetain(o: Id) -> Id {
            objc_retain(o)
        }

        fn CFRelease(o: Id) {
            objc_release(o)
        }

        fn CFAutorelease(o: Id) -> Id {
            objc_autorelease(o)
        }

        fn CFMakeCollectable(o: Id) -> Id {
            o
        }

        fn CFBridgingRetain(o: Id) -> Id {
            objc_retain(o)
        }

        fn CFBridgingRelease(o: Id) -> Id {
            objc_autorelease(o)
        }

        fn CFGetRetainCount(o: Id) -> isize {
            msg!(o, "retainCount", () -> usize) as isize
        }

        fn CFEqual(a: Id, b: Id) -> bool {
            equal(a, b)
        }

        fn CFHash(o: Id) -> usize {
            hash(o)
        }

        fn CFGetTypeID(o: Id) -> usize {
            if o == 0 {
                return 0;
            }
            let mut c = isa(o);
            let t = TYPES.lock().unwrap();
            while c != 0 {
                if let Some(i) = t.iter().position(|x| x.1 == c) {
                    return i + 1;
                }
                c = superclass(c);
            }
            0
        }

        fn CFCopyTypeIDDescription(t: usize) -> Id {
            let name = TYPES
                .lock()
                .unwrap()
                .get(t.wrapping_sub(1))
                .map_or("CFType", |x| x.0);
            objc_retain(string(&format!(
                "CF{}",
                name.trim_start_matches("__NSCF").trim_start_matches("NS")
            )))
        }

        fn CFCopyDescription(o: Id) -> Id {
            if o == 0 {
                0
            } else {
                objc_retain(msg!(o, "description", () -> Id))
            }
        }

        fn CFShow(o: Id) {
            eprintln!("{}", describe(o))
        }

        fn CFGetAllocator(o: Id) -> Id {
            0
        }

        fn CFAllocatorGetDefault() -> Id {
            0
        }

        fn CFAllocatorSetDefault(a: Id) {}

        fn CFAllocatorCreate(a: Id, c: *const [usize; 9]) -> Id {
            let o = create(cls!("__NSCFAllocator"));
            let c = *c;
            if c[2] != 0 {
                std::mem::transmute::<usize, extern "C" fn(usize) -> usize>(c[2])(c[1]);
            }
            ivars::<Allocator>(o).0.set(c);
            o
        }

        fn CFAllocatorAllocate(a: Id, n: isize, hint: usize) -> usize {
            if n <= 0 || a == allocator_null() {
                return 0;
            }
            match context(a) {
                Some(context) => {
                    std::mem::transmute::<usize, extern "C" fn(isize, usize, usize) -> usize>(context[5])(
                        n, hint, context[1],
                    )
                }
                None => crate::mac::malloc(n as usize),
            }
        }

        fn CFAllocatorReallocate(a: Id, p: usize, n: isize, hint: usize) -> usize {
            if a == allocator_null() {
                return 0;
            }
            match context(a) {
                Some(context) if context[6] != 0 => std::mem::transmute::<
                    usize,

                    extern "C" fn(usize, isize, usize, usize) -> usize,
                >(context[6])(p, n, hint, context[1]),
                _ => crate::mac::realloc(p, n.max(0) as usize),
            }
        }

        fn CFAllocatorDeallocate(a: Id, p: usize) {
            if a == allocator_null() || p == 0 {
                return;
            }
            if let Some(c) = try_ivars::<Allocator>(a)
                .map(|c| c.0.get())
                .filter(|c| c[5] != 0 || c[7] != 0)
            {
                if c[7] != 0 {
                    std::mem::transmute::<usize, extern "C" fn(usize, usize)>(c[7])(p, c[1]);
                }
                return;
            }
            crate::mac::free(p)
        }

        fn NSStringFromClass(c: Class) -> Id {
            if c == 0 {
                0
            } else {
                string(runtime_of(c).name)
            }
        }

        fn NSClassFromString(n: Id) -> Class {
            if n == 0 {
                0
            } else {
                class_named(&text(n)).unwrap_or(0)
            }
        }

        fn NSStringFromSelector(s: Sel) -> Id {
            if s == 0 {
                0
            } else {
                string(&sel_name(s))
            }
        }

        fn NSSelectorFromString(n: Id) -> Sel {
            if n == 0 {
                0
            } else {
                sel(&text(n))
            }
        }

        fn NSStringFromProtocol(p: Id) -> Id {
            if p == 0 {
                0
            } else {
                string(&astr(read_at(p + 8)))
            }
        }

        fn NSIncrementExtraRefCount(o: Id) {
            objc_retain(o);
        }

        fn NSExtraRefCount(o: Id) -> usize {
            msg!(o, "retainCount", () -> usize) - 1
        }

        fn NSPageSize() -> usize {
            4096
        }

        fn NSRoundUpToMultipleOfPageSize(n: usize) -> usize {
            (n + 4095) & !4095
        }

        fn NSRoundDownToMultipleOfPageSize(n: usize) -> usize {
            n & !4095
        }
    }
}

pub fn null() -> Id {
    static N: OnceLock<Id> = OnceLock::new();
    *N.get_or_init(|| unsafe { create(class("NSNull")) })
}

pub fn allocator_null() -> Id {
    static N: OnceLock<Id> = OnceLock::new();
    *N.get_or_init(|| unsafe { create(class("__NSCFAllocator")) })
}

pub fn list(map: &mut HashMap<&'static str, usize>) {
    for f in [
        base::list,
        ids::list,
        string::list,
        format::list,
        array::list,
        dict::list,
        set::list,
        number::list,
        data::list,
        exception::list,
        charset::list,
        runloop::list,
        date::list,
        notify::list,
        url::list,
        bundle::list,
        files::list,
        plist::list,
        process::list,
        task::list,
        keyboard::list,
        types::list,
        events::list,
    ] {
        f(map);
    }
    for f in [
        array::constants,
        dict::constants,
        number::constants,
        exception::constants,
        runloop::constants,
        date::constants,
        kvc::constants,
        notify::constants,
        thread::constants,
        bundle::constants,
        files::constants,
        process::constants,
        task::constants,
        keyboard::constants,
        types::constants,
    ] {
        f(map);
    }
    map.insert("kCFAllocatorDefault", cell(0));
    map.insert("kCFAllocatorNull", cell(allocator_null()));
    for name in [
        "kCFAllocatorSystemDefault",
        "kCFAllocatorMalloc",
        "kCFAllocatorMallocZone",
        "kCFAllocatorUseContext",
    ] {
        map.insert(name, cell(0));
    }
    map.insert("kCFNull", cell(null()));
}

pub fn register() {
    for f in [
        base::register,
        string::register,
        array::register,
        dict::register,
        set::register,
        number::register,
        data::register,
        exception::register,
        charset::register,
        runloop::register,
        runloop::register_more,
        date::register,
        date::register_more,
        kvc::register,
        kvc::register_more,
        notify::register,
        thread::register,
        thread::register_more,
        thread::register_ops,
        url::register,
        bundle::register,
        files::register,
        files::register_more,
        plist::register,
        process::register,
        archive::register,
        archive::register_more,
        task::register,
        keyboard::register,
        events::register,
        format::register_more,
        array::register_more,
        dict::register_more,
        set::register_more,
        exception::register_more,
    ] {
        f();
    }
    for name in [
        "__NSCFBoolean",
        "NSString",
        "NSArray",
        "NSDictionary",
        "NSCountedSet",
        "NSSet",
        "NSNumber",
        "NSData",
        "NSDate",
        "NSNull",
        "NSError",
        "NSURL",
        "NSUUID",
        "__NSCFAllocator",
        "NSLocale",
        "NSTimeZone",
        "NSBundle",
        "NSRunLoop",
        "__NSCFRunLoopSource",
        "__NSCFRunLoopObserver",
        "NSTimer",
        "NSCharacterSet",
        "NSAttributedString",
        "NSNotificationCenter",
        "NSInputStream",
        "NSOutputStream",
    ] {
        type_id(name);
    }
}
