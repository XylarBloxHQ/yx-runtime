use std::ffi::{c_char, c_int, c_void, CString};
use std::path::PathBuf;

use crate::files::data_dir;

pub const ZIP: &str = if cfg!(target_os = "macos") {
    "/usr/lib/libz.1.dylib"
} else if cfg!(target_os = "freebsd") {
    "libz.so.6"
} else {
    "libz.so.1"
};

extern "C" {
    fn dlopen(n: *const c_char, f: c_int) -> *mut c_void;
    fn dlsym(h: *mut c_void, n: *const c_char) -> *mut c_void;
}

fn open_library(file: &str) -> usize {
    let file = CString::new(file).unwrap();
    unsafe { dlopen(file.as_ptr(), 2) as usize }
}

pub fn own_libraries() -> PathBuf {
    data_dir().join("lib")
}

pub fn library(name: &str) -> usize {
    match open_library(name) {
        0 => open_library(&own_libraries().join(name).to_string_lossy()),
        found => found,
    }
}

pub fn symbol(l: usize, name: &str) -> usize {
    let n = CString::new(name).unwrap();
    if l == 0 {
        0
    } else {
        unsafe { dlsym(l as *mut c_void, n.as_ptr()) as usize }
    }
}

macro_rules! c {
    ($f:expr, ($($t:ty),*) -> $r:ty, $($a:expr),*) => {
        std::mem::transmute::<usize, extern "C" fn($($t),*) -> $r>($f)($($a),*)
    };
}

pub(crate) use c;

#[macro_export]
macro_rules! dynlib {
    ($s:ident $p:literal [$($f:literal),*] { $($n:ident: fn($($a:tt)*) $(-> $r:ty)?,)* }) => {
        struct $s { $($n: unsafe extern "C" fn($($a)*) $(-> $r)?,)* }

        impl $s {
            #[allow(clippy::missing_transmute_annotations)]
            fn load() -> Option<$s> {
                let l = [$($f),*].iter().map(|n| $crate::library::library(n)).find(|l| *l != 0)?;
                Some($s {
                    $(
                        $n: {
                            let a = $crate::library::symbol(l, concat!($p, stringify!($n)));
                            if a == 0 {
                                return None;
                            }
                            unsafe { std::mem::transmute::<usize, _>(a) }
                        },
                    )*
                })
            }
        }
    };
}
