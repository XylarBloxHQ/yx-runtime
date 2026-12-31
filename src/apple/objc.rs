use std::ffi::{c_char, CStr, CString};

pub type Id = usize;
pub type Selector = usize;

#[link(name = "objc")]
extern "C" {
    pub fn objc_msgSend();
    fn objc_getClass(name: *const c_char) -> Id;
    fn sel_registerName(name: *const c_char) -> Selector;
    fn objc_autoreleasePoolPush() -> usize;
    fn objc_autoreleasePoolPop(pool: usize);
    fn objc_allocateClassPair(parent: Id, name: *const c_char, extra: usize) -> Id;
    fn objc_registerClassPair(class: Id);
    fn class_addMethod(class: Id, name: Selector, code: usize, kinds: *const c_char) -> i8;
}

#[link(name = "AppKit", kind = "framework")]
extern "C" {}

macro_rules! send {
    ($to:expr, $name:literal, ($($kind:ty),*) -> $result:ty $(, $value:expr)* $(,)?) => {{
        type Send = unsafe extern "C" fn(
            $crate::apple::objc::Id,
            $crate::apple::objc::Selector
            $(, $kind)*
        ) -> $result;
        let code = $crate::apple::objc::objc_msgSend as *const ();
        let send = std::mem::transmute::<*const (), Send>(code);
        send($to, $crate::apple::objc::selector($name) $(, $value)*)
    }};
}

pub(crate) use send;

fn c_text(text: &str) -> CString {
    CString::new(text.replace('\0', "")).unwrap_or_default()
}

pub fn class(name: &str) -> Id {
    unsafe { objc_getClass(c_text(name).as_ptr()) }
}

pub fn selector(name: &str) -> Selector {
    unsafe { sel_registerName(c_text(name).as_ptr()) }
}

pub fn string(text: &str) -> Id {
    let text = c_text(text);
    unsafe {
        send!(
            class("NSString"),
            "stringWithUTF8String:",
            (*const c_char) -> Id,
            text.as_ptr()
        )
    }
}

pub fn text_of(string: Id) -> String {
    if string == 0 {
        return String::new();
    }
    let text = unsafe { send!(string, "UTF8String", () -> *const c_char) };
    if text.is_null() {
        return String::new();
    }
    unsafe { CStr::from_ptr(text) }
        .to_string_lossy()
        .into_owned()
}

pub fn items_of(list: Id) -> Vec<Id> {
    unsafe {
        let count = send!(list, "count", () -> usize);
        (0..count)
            .map(|index| send!(list, "objectAtIndex:", (usize) -> Id, index))
            .collect()
    }
}

pub fn in_a_pool<T>(work: impl FnOnce() -> T) -> T {
    let pool = unsafe { objc_autoreleasePoolPush() };
    let result = work();
    unsafe { objc_autoreleasePoolPop(pool) };
    result
}

pub fn new_class(name: &str, methods: &[(&str, usize, &CStr)]) -> Id {
    unsafe {
        let new = objc_allocateClassPair(class("NSObject"), c_text(name).as_ptr(), 0);
        for (method, code, kinds) in methods {
            class_addMethod(new, selector(method), *code, kinds.as_ptr());
        }
        objc_registerClassPair(new);
        new
    }
}
