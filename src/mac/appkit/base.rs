pub use std::cell::{Cell, RefCell};

pub use crate::mac::graphics::{Matrix, Point, Rect, Size};
pub use crate::mac::objc::*;
pub use crate::{classes, extend, msg, parent};

#[derive(Default)]
pub struct Own(Cell<Id>);

impl Own {
    pub fn get(&self) -> Id {
        self.0.get()
    }

    pub fn set(&self, object: Id) {
        unsafe {
            let old = self.0.replace(objc_retain(object));
            objc_release(old);
        }
    }

    pub fn new(o: Id) -> Own {
        unsafe { Own(Cell::new(objc_retain(o))) }
    }

    pub fn adopt(&self, object: Id) {
        unsafe {
            objc_release(self.0.replace(object));
        }
    }
}

impl Clone for Own {
    fn clone(&self) -> Own {
        Own::new(self.get())
    }
}

impl Drop for Own {
    fn drop(&mut self) {
        unsafe {
            objc_release(self.0.replace(0));
        }
    }
}

#[derive(Default)]
pub struct Weak(Cell<usize>);

impl Weak {
    pub fn get(&self) -> Id {
        if self.0.get() == 0 {
            return 0;
        }
        unsafe { objc_autorelease(objc_loadWeakRetained(self.0.as_ptr() as usize)) }
    }

    pub fn set(&self, object: Id) {
        unsafe {
            objc_storeWeak(self.0.as_ptr() as usize, object);
        }
    }
}

impl Drop for Weak {
    fn drop(&mut self) {
        if self.0.get() != 0 {
            self.set(0);
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Insets {
    pub top: f64,
    pub left: f64,
    pub bottom: f64,
    pub right: f64,
}

#[macro_export]
macro_rules! props {
    (@enc $t:ty) => {
        <$t as $crate::mac::appkit::base::Enc>::E
    };
    (@one b $m:ident $o:ty, $g:literal $s:literal $f:ident $t:ty) => {{
        unsafe extern "C" fn g(me: Id, _: Sel) -> bool { ivars::<$o>(me).$f.get() }

        unsafe extern "C" fn s(me: Id, _: Sel, v: i8) {
            ivars::<$o>(me).$f.set(v != 0);
        }
        $m.push(Method { sel: $g, enc: "c@:", imp: g as *const () as usize });
        $m.push(Method { sel: $s, enc: "v@:c", imp: s as *const () as usize });
    }};
    (@one n $m:ident $o:ty, $g:literal $s:literal $f:ident $t:ty) => {{
        unsafe extern "C" fn g(me: Id, _: Sel) -> $t { ivars::<$o>(me).$f.get() }

        unsafe extern "C" fn s(me: Id, _: Sel, v: $t) {
            ivars::<$o>(me).$f.set(v);
        }
        $m.push(Method {
            sel: $g,
            enc: concat!($crate::enc!($t), "@:"),
            imp: g as *const () as usize
        });
        $m.push(Method {
            sel: $s,
            enc: concat!("v@:", $crate::enc!($t)),
            imp: s as *const () as usize
        });
    }};
    (@one c $m:ident $o:ty, $g:literal $s:literal $f:ident $t:ty) => {{
        unsafe extern "C" fn g(me: Id, _: Sel) -> Id { ivars::<$o>(me).$f.get() }

        unsafe extern "C" fn s(me: Id, _: Sel, v: Id) {
            ivars::<$o>(me).$f.adopt(msg!(v, "copy", () -> Id));
        }
        $m.push(Method { sel: $g, enc: "@@:", imp: g as *const () as usize });
        $m.push(Method { sel: $s, enc: "v@:@", imp: s as *const () as usize });
    }};
    (@one $k:tt $m:ident $o:ty, $g:literal $s:literal $f:ident $t:ty) => {{
        unsafe extern "C" fn g(me: Id, _: Sel) -> Id { ivars::<$o>(me).$f.get() }

        unsafe extern "C" fn s(me: Id, _: Sel, v: Id) {
            ivars::<$o>(me).$f.set(v);
        }
        $m.push(Method { sel: $g, enc: "@@:", imp: g as *const () as usize });
        $m.push(Method { sel: $s, enc: "v@:@", imp: s as *const () as usize });
    }};
    ($n:ident, $c:ident, $o:ty { $($k:tt $g:literal $s:literal $f:ident $t:ty),* $(,)? }) => {
        #[allow(clippy::vec_init_then_push)]
        pub fn $n() {
            let mut m: Vec<Method> = vec![];
            $($crate::props!(@one $k m $o, $g $s $f $t);)*
            add_methods(stringify!($c), m, vec![]);
        }
    };
}

#[macro_export]
macro_rules! enc {
    (f64) => {
        "d"
    };
    (f32) => {
        "f"
    };
    (i64) => {
        "q"
    };
    (usize) => {
        "Q"
    };
    (i32) => {
        "i"
    };
    (u32) => {
        "I"
    };
    (Rect) => {
        "{CGRect={CGPoint=dd}{CGSize=dd}}"
    };
    (Size) => {
        "{CGSize=dd}"
    };
    (Point) => {
        "{CGPoint=dd}"
    };
    (Insets) => {
        "{NSEdgeInsets=dddd}"
    };
    ($t:ty) => {
        "?"
    };
}

pub unsafe fn list_of(list: &[Id]) -> Id {
    msg!(
        class("NSArray"),
        "arrayWithObjects:count:",
        (*const Id, usize) -> Id,
        list.as_ptr(),
        list.len()
    )
}

pub unsafe fn each(object: Id) -> Vec<Id> {
    let n = msg!(object, "count", () -> usize);
    (0..n)
        .map(|i| msg!(object, "objectAtIndex:", (usize) -> Id, i))
        .collect()
}

pub unsafe fn get(d: Id, k: &str) -> Id {
    msg!(d, "objectForKey:", (Id) -> Id, cfstr(k))
}

pub unsafe fn same(a: Id, b: Id) -> bool {
    a == b || a != 0 && b != 0 && msg!(a, "isEqual:", (Id) -> i8, b) != 0
}

pub unsafe fn post(name: &str, o: Id) {
    post_with(name, o, 0)
}

pub unsafe fn post_with(name: &str, object: Id, info: Id) {
    let c = msg!(class("NSNotificationCenter"), "defaultCenter", () -> Id);
    msg!(
        c,
        "postNotificationName:object:userInfo:",
        (Id, Id, Id) -> (),
        cfstr(name),
        object,
        info
    );
}

pub unsafe fn tell(object: Id, selector: Sel, a: Id) -> Id {
    if object == 0 || selector == 0 {
        return 0;
    }
    std::mem::transmute::<*const (), unsafe extern "C" fn(Id, Sel, Id) -> Id>(
        objc_msgSend as *const (),
    )(object, selector, a)
}

pub unsafe fn hand<T>(object: Id, text: &str, v: T) {
    if responds(object, text) {
        std::mem::transmute::<*const (), unsafe extern "C" fn(Id, Sel, T)>(
            objc_msgSend as *const (),
        )(object, sel(text), v)
    }
}

pub fn many(c: &str, enc: &'static str, f: usize, names: &'static str) {
    add_methods(
        c,
        names
            .split_whitespace()
            .map(|name| Method {
                sel: name,
                enc,
                imp: f,
            })
            .collect(),
        vec![],
    );
}

pub unsafe fn new(c: &str) -> Id {
    objc_autorelease(msg!(msg!(class(c), "alloc", () -> Id), "init", () -> Id))
}

#[macro_export]
macro_rules! parent {
    ($n:literal, $me:expr, $s:literal, ($($t:ty),*) -> $r:ty $(, $a:expr)*) => {{
        let f = method(superclass(class($n)), sel($s)).unwrap();
        std::mem::transmute::<usize, unsafe extern "C" fn(Id, Sel $(, $t)*) -> $r>(f)(
            $me,
            sel($s) $(, $a)*
        )
    }};
}

pub use crate::mac::foundation::type_id;
